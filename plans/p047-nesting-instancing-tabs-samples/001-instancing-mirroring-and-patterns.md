# Milestone p47-m1 Implementation Plan — Patterned Model Instancing, Reflection Mirroring, & CLI/MCP Parity

## Goal

Extend ChipCutter's multi-model setup composition architecture to support **parametric patterned model instancing** (2D rectangular arrays, polar/circular arrays, and mirrored copies) and **per-placement reflection mirroring** (`mirror_x`, `mirror_y`) across `chip-cad`, `chip-cam`, `chip-project`, `chip-cli`, and `chip-mcp`. Every mirrored part (`det = -1`) must preserve strict right-handed B-Rep and triangle-mesh geometry inside `CadDocument::compose`, every patterned instance must carry a deterministic `instance_id` addressable via `#<instance_id>` selectors, and every placement or pattern mutation must invalidate `ToolpathCache` via `setup_header_bytes` and mark affected/downstream operations `Dirty`.

---

## Scope & Ownership

- **Branch / Worktree:** `phase-47-m1` / `../ChipCutter-wt-p47-m1` (Wave 1 — 100% disjoint from `p47-m2` and `p47-m3`)
- **Crates & Files Owned:**
  - `crates/chip-cad/src/compose.rs`:
    - Extend `PartKey` with `#[serde(default, skip_serializing_if = "Option::is_none")] pub instance_id: Option<String>` and helpers (`PartKey::with_instance(...)`, `PartKey::instance_suffix()`).
    - Extend `ComposedPartInput<'a>` with `pub mirror_x: bool` and `pub mirror_y: bool` (defaulting to `false`).
    - Implement exact right-handed reflection handling inside `CadDocument::compose` whenever `mirror_x ^ mirror_y` (`det = -1`), plus double-mirror (`mirror_x && mirror_y`, `det = +1` 180-degree Z rotation).
    - Preserve lossless `ComposedCadProvenance` lookup for both legacy (`instance_id: None`) and instanced (`instance_id: Some(...)`) placements.
  - `crates/chip-cam/src/`:
    - `setup.rs` — extend `SetupPartPlacement` with `#[serde(default, skip_serializing_if = "Option::is_none")] pub instance_id: Option<String>`, `#[serde(default, skip_serializing_if = "Option::is_none")] pub pattern_id: Option<String>`, `#[serde(default)] pub mirror_x: bool`, and `#[serde(default)] pub mirror_y: bool`; update `part_key()`, `matches_key(...)`, and `is_identity()` semantics cleanly while keeping legacy `.chip.toml` deserialization bit-for-bit compatible.
    - `nesting.rs` (new module re-exported from `lib.rs`) — define serializable `PartPatternSpec` (`Rectangular2D`, `Polar2D`, `Mirror`), `MirrorPlane` (`YZ` / `XZ` / custom plane), `PatternGroupRecord`, and pure deterministic coordinate/frame validation helpers.
  - `crates/chip-project/src/`:
    - `patterns.rs` (new module re-exported from `lib.rs`) — implement `apply_part_pattern(...)`, `clear_part_pattern(...)`, and deterministic instance expansion (`pattern_id`, sequential `instance_id`s like `"pat_1_r0_c1"` or `"pat_1_i2"`, source-part pose inheritance, mirror flags, duplicate-ID prevention, dirty-op & compose-cache invalidation).
    - `placement.rs` — extend part selector parsing/formatting (`<model_id>[:<body_index>][#<instance_id>]`), update `compose_setup_cad_document` to forward `mirror_x`/`mirror_y` and `PartKey.instance_id`, and allow `set_part_pose` to update `mirror_x`/`mirror_y` cleanly.
    - `cache.rs` — include `instance_id`, `pattern_id`, `mirror_x`, and `mirror_y` of every `SetupPartPlacement` in `setup_header_bytes(...)` so mirrored/patterned edits never serve stale cached toolpaths.
  - `crates/chip-cli/src/commands/setup/`:
    - `args.rs` — add `PatternParts(Box<SetupPatternPartsArgs>)` to `SetupCommands` and extend `SetupSetPartPoseArgs` with `--mirror-x <BOOL>` and `--mirror-y <BOOL>` (boxed where needed so `size_of::<Cli>() <= 64` and `size_of::<Commands>() <= 32`).
    - `nesting_patterns.rs` (new submodule wired in `mod.rs`) — implement `run_setup_pattern_parts` (`--mode rect|polar|mirror`, `--source-part`, `--count-x`, `--count-y`, `--spacing-x`, `--spacing-y`, `--count`, `--radius`, `--start-angle`, `--step-angle`, `--mirror-plane`, `--offset`, `--replace-pattern`, `--json`).
    - `pose_rotary.rs` — wire `--mirror-x` and `--mirror-y` in `run_setup_set_part_pose`.
    - `tests.rs` — add unit tests for CLI parsing, `#<instance_id>` resolution, reflection flags, pattern generation, and Windows stack size assertions.
  - `crates/chip-mcp/src/`:
    - `executor/nesting_patterns.rs` (new module — **never** add to `executor/setups_workholding.rs`, which is already at `2,451` LOC!) — implement `tool_setup_pattern_parts`.
    - `catalog/tools_schema.rs` & `executor/mod.rs` — register `setup_pattern_parts` schema and dispatch route; extend `setup_set_part_pose` schema/dispatch cleanly with `mirror_x` / `mirror_y` (delegating mirror validation helper into `nesting_patterns.rs` so `setups_workholding.rs` stays well below `2,500` LOC).
  - Documentation & Skill Parity:
    - Regenerate / update `docs/cli-reference.md`, `docs/cli-reference.html`, and `skills/chipcutter-cli/SKILL.md` so `cli_docs_parity` and `cli_skill_parity` pass cleanly.
- **New Dependencies:** None (`0` new external crates).
- **Invariants Preserved:**
  - `chip-cad`, `chip-cam`, `chip-project`, `chip-cli`, and `chip-mcp` remain strictly free of `egui`/`eframe`/`wgpu`.
  - All geometry math uses `f64` millimeters and `chip-math` epsilons; zero `unwrap()`/`expect()` outside `#[cfg(test)]`.
  - `crates/chip-mcp/src/executor/setups_workholding.rs` remains untouched or strictly `<= 2,460` LOC; every touched/new `.rs` file remains `<= 2,500` LOC.
  - `size_of::<Cli>() <= 64`, `size_of::<Commands>() <= 32`, `cli_parser_fits_inside_small_windows_stack`, `cli_docs_parity`, and `cli_skill_parity` all pass.

---

## Proposed Design

### 1. Reflection-Safe `CadDocument::compose` (`crates/chip-cad/src/compose.rs`)

1. **`PartKey` Identity:**
   - Add `#[serde(default, skip_serializing_if = "Option::is_none")] pub instance_id: Option<String>` to `PartKey`.
   - `PartKey::whole_model` and `PartKey::model_body` initialize `instance_id: None`, preserving 100% compatibility with existing serialized projects and `ComposedCadProvenance` keys.
2. **Reflection Math (`mirror_x`, `mirror_y`):**
   - Apply local-frame scale `S = diag(sx, sy, 1.0)` (`sx = -1.0` if `mirror_x` else `1.0`; `sy = -1.0` if `mirror_y` else `1.0`) in part-local coordinates **before** applying `RigidFrame3` (or equivalently around the part's local center / origin per specification, documented consistently across compose, bounds, and gizmo).
   - Compute `is_odd_reflection = mirror_x ^ mirror_y` (`det(S) = -1.0`).
   - When `is_odd_reflection` is `true`:
     - **Points & Vectors:** Transform points `p' = R * (S * p) + t`; transform normals via cofactor matrix `(det = -1)` and normalize (`n' = (R * (S * n)).normalize()`), guaranteeing outward-pointing surface normals without flipping inside-out.
     - **Triangle Meshes (`FaceTriangle`, `MeshTriangle`, `RenderMesh`):** Swap triangle vertex indices `[i0, i1, i2]` → `[i0, i2, i1]` so every triangle remains counter-clockwise (right-handed outward normal) for both `wgpu` backface culling and `chip-sim` / BVH raycasts.
     - **B-Rep Topology (`BRepFace`, `BRepLoop`, `BRepEdge`, `CurveKind`):**
       - Reverse the cyclic edge ordering in every `BRepLoop` and invert each `OrientedEdgeUse.reversed` flag (preserving the invariant that outer loops stay CCW and inner hole loops stay CW relative to the face outward normal).
       - Transform `CurveKind::CircleArc` center, plane normal, and tangent/sweep direction cleanly under reflection so `ArcPolyline2D` extraction preserves exact signed bulge and `G2`/`G3` arc sense.
       - Recompute `Aabb3`, `GeometricSignature`, and `SurfaceKind` plane/cylinder/cone axes using the reflected right-handed basis.
   - Verify with unit tests that composing a mirrored box/bracket with a circular pocket produces strictly positive signed volume, outward normals on all 6 faces, valid CCW outer loops / CW hole loops, and exact mirrored `Aabb3`.

### 2. Pattern Specifications & Expansion (`crates/chip-cam/src/nesting.rs`, `crates/chip-project/src/patterns.rs`)

1. **`PartPatternSpec`:**
   - `Rectangular2D { count_x: u32, count_y: u32, spacing_x_mm: f64, spacing_y_mm: f64, alternating_mirror_x: bool }`:
     - Validate `count_x >= 1`, `count_y >= 1`, `count_x * count_y >= 2`, `count_x * count_y <= MAX_PATTERN_INSTANCES` (e.g. `256`), finite positive spacing (`spacing_x_mm > 0.0`, `spacing_y_mm > 0.0`, or explicit edge-to-edge gap mode converted via part AABB width/height).
   - `Polar2D { count: u32, center_xy_mm: [f64; 2], radius_mm: f64, start_angle_deg: f64, step_angle_deg: Option<f64>, rotate_instances: bool }`:
     - Validate `count >= 2`, finite `center_xy_mm`, finite `radius_mm >= 0.0`, finite angles; default `step_angle_deg` to `360.0 / count as f64`.
     - When `rotate_instances` is `true`, accumulate Z rotation per instance (`start_angle_deg + i * step_deg`).
   - `Mirror { plane: MirrorPlane, offset_mm: f64, keep_original: bool }`:
     - Reflects source part across X (`YZ` plane at `x = offset_mm`, toggling `mirror_x` and reflecting X translation `x' = 2*offset_mm - x`) or across Y (`XZ` plane at `y = offset_mm`, toggling `mirror_y` and reflecting Y translation `y' = 2*offset_mm - y`).
2. **Deterministic Expansion & `#<instance_id>` Selectors:**
   - `apply_part_pattern(project, setup_idx, source_key, spec, pattern_id)` replaces any prior placements carrying the same `pattern_id` (making pattern edits idempotent), emits deterministic `SetupPartPlacement` entries with `instance_id` (`Some("r0_c1")`, `Some("polar_1")`, `Some("mirror_x")`, etc.), sorts deterministically, invalidates `ToolpathCache` / CAD compose cache, and calls `mark_ops_dirty_with_rest`.
   - `parse_part_key_selector` in `crates/chip-project/src/placement.rs` supports:
     - `model_id` (`body_index: None, instance_id: None`)
     - `model_id:0` (`body_index: Some(0), instance_id: None`)
     - `model_id#r0_c1` (`body_index: None, instance_id: Some("r0_c1")`)
     - `model_id:0#r0_c1` (`body_index: Some(0), instance_id: Some("r0_c1")`)
   - Return structured `ProjectError` on unknown selector, invalid counts/spacing, or non-finite numbers.

### 3. Cache Invalidation, CLI, & MCP Parity

- **`cache.rs`:** Hash `placement.instance_id`, `placement.pattern_id`, `placement.mirror_x`, and `placement.mirror_y` inside `setup_header_bytes(...)` so changing a mirror flag or pattern instance immediately invalidates cached toolpaths.
- **`chip-cli`:**
  - `chipcutter setup pattern-parts --project <FILE> --setup <ID> --source-part <KEY> --mode <rect|polar|mirror> ... [--json]`
  - `chipcutter setup set-part-pose --project <FILE> --setup <ID> --part <KEY> [--mirror-x <BOOL>] [--mirror-y <BOOL>] ...`
- **`chip-mcp`:**
  - New `crates/chip-mcp/src/executor/nesting_patterns.rs` implementing `tool_setup_pattern_parts` (`setup_pattern_parts` tool) returning `{ pattern_id, instance_count, placements: [...] }`, plus mirror helper invoked for `setup_set_part_pose`.

---

## BDD Scenarios Prepared

- Prepares the core engine, CLI, and MCP surface for `behavior/setups/patterned_model_instancing.feature` (`4` scenarios, untagged in `p47-m6`).

---

## Verification Plan

1. **Core, CLI, & MCP Unit Tests:**
   - `cargo test --locked -p chip-cad -p chip-cam -p chip-project` (including `det = -1` mirrored solid signed volume, outward normals, CCW/CW loop orientation, `CircleArc` reflection, pattern expansion idempotency, `#<instance_id>` selector parsing, and `setup_header_bytes` invalidation tests).
   - `cargo test --locked -p chip-cli` (including `cli_parser_fits_inside_small_windows_stack`, `size_of::<Cli>() <= 64`, `size_of::<Commands>() <= 32`, `cli_docs_parity`, and `cli_skill_parity`).
   - `cargo test --locked -p chip-mcp` (including `setup_pattern_parts` and `setup_set_part_pose` mirror tests).
2. **Lint & Format:**
   - `cargo fmt --all -- --check`
   - `cargo clippy --locked -p chip-cad -p chip-cam -p chip-project -p chip-cli -p chip-mcp --all-targets -- -D warnings`
3. **File Size Guardrail Check:**
   - Confirm `crates/chip-mcp/src/executor/setups_workholding.rs` stays `<= 2,500` LOC (ideally untouched at `2,451` LOC) and every touched/new `.rs` file is `<= 2,500` LOC.
