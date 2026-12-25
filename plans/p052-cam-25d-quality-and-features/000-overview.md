[Roadmap](../../specs/10-roadmap.md) | [Backlog](../../BACKLOG.md)

# Phase 52 — 2.5D CAM Cut-Quality Fixes, Vertical-Face Open Pockets, & Mesh 2.5D Feature Extraction (Shipped — v0.52.0, p52-m1–p52-m5)

Delivers three high-impact 2.5D CAM cut-quality and usability upgrades across ChipCutter's 21-crate workspace with **zero new external Rust crates** and **zero breaking `.chip.toml` schema changes**. Builds directly on `v0.51.0` (`fdc09275`) by uniting three scheduled 2.5D CAM capabilities moved atomically from `BACKLOG.md`:

1. **V-Carve Arc & Post-Processing Crop-Circle Fixes (`p52-m1`):** Eliminates physical-machine unexpected full-circle ("crop-circle") cuts during flat-depth V-Carving and biarc-fitted vector/typography machining across four defense-in-depth layers: quantization-exact `f64` + `f32` GRBL/Smoothieware arc validation and automatic `G1` linearization fallback in `chip-post`, dialect-aware `G91.1` arc-center mode headers, micro-arc/huge-radius degeneration guards in `chip-cl`, `chip-math`, `chip-geom2d`, `chip-sketch`, and `chip-cam`, and tightened `0.005 mm` radius-mismatch plus `f32` wraparound diagnostics in `chip-gcode`—verified by a faithful GRBL 1.1 + Smoothieware `f32` firmware oracle and curved TTF/SVG torture matrix across `carvera`, `grbl`, `grblhal_atc`, and `linuxcnc` in both `G21` mm and `G20` inch.
2. **Open-Pocket from Single Vertical Face (`p52-m2`):** Enables 2D Pocket (`ContourParallel`, `ZigZag`) and 2D Adaptive clearing directly from a single selected vertical planar, convex vertical cylindrical (e.g., rounding off the end of a rectangular bar), concave vertical cylindrical (open notch), or vertical extruded NURBS face without constructing a closed XY sketch loop. Infers exact stock-bounded open half-space regions with convex tangent overrun (eliminating corner cusps), automatic `FromSelection` Top/Bottom Z heights, and automatic part Z-slab anti-gouge protection—sharing one region resolver between `pocket2d` and `boundary_preview.rs` while splitting the `2,406`-LOC `pocket2d.rs` monolith cleanly into a modular directory.
3. **STL / Mesh 2.5D Feature Extraction & Cross-Surface Synergy (`p52-m3`, `p52-m4`):** Introduces a pure-Rust zero-dependency triangle-mesh segmentation pipeline in `chip-cad` that automatically detects selectable flat Z-planes, internal cylindrical holes, external cylindrical bosses (with tangent flat-wall exclusion so rounded bar ends separate cleanly from flat bar sides), and exact arc-preserving outer silhouettes on imported STL/OBJ/3MF meshes (`MeshImportOptions::extract_features`, default `true` with `250,000`-triangle guard). Resolves five critical CAD/CAM integration invariants (`build_wcs_tri_mesh` double-counting, `CadDocument::transformed` feature preservation, `CadDocument::compose` multi-model/pattern/mirror remapping, exact silhouette fallback, and GUI Entity Inspector + CLI `inspect` / MCP feature reporting) so prismatic STLs run fast 2.5D strategies (`Facing`, `Pocket2D`, `Contour2D`, `DrillBore`, `ChamferTrace`, `ThreadMill`) and vertical-face open pockets end-to-end.

---

## Architecture & Defense-in-Depth Pipeline Map

```text
  p52-m1 (V-Carve Arc & Post Crop-Circle Guards)
  ──────────────────────────────────────────────
  Layer 3 (Geometry): chip-geom2d::offset (R <= 5000 mm), chip-sketch::{curve_fit (R <= 2000 mm), heal_chain},
                      chip-cam::avoid_regions (degenerate clipped micro/huge-R arcs -> Line)
        │
        ▼
  Layer 2 (CL & Math): chip-cl::toolpath (1e-7 gap, micro/huge-R linearization, explicit full-circle guard),
                       chip-math::geom2d (signed_sweep_rad), chip-cam::strategies::vcarve (exact start)
        │
        ▼
  Layer 1 (Post): chip-post::{modal (last_emitted_pos_mm), profile (arc safety bounds + emit_arc_ijk_mode_code),
                  cycles_arcs (quantized f64 + f32 GRBL/Smoothieware check -> auto G1 fallback, 175° R-cap, G19 fix),
                  emitter (dialect-aware G91.1 header)}
        │
        ▼
  Layer 4 (Backplot): chip-gcode::arcs (RADIUS_WARN_TOL_MM = 0.005 mm, f32 5e-7f wraparound & implicit full-circle warnings)


  p52-m2 (Open-Pocket from Single Vertical Face)            p52-m3 + p52-m4 (STL / Mesh 2.5D Feature Extraction)
  ──────────────────────────────────────────────            ────────────────────────────────────────────────────
  GeometrySelectionItem::PlanarFace (unchanged schema!)     chip-cad::mesh::{features, cylinder_fit, loops}
        │                                                   (manifold half-edges -> coplanar patches -> cylinder
        ▼                                                    Jacobi/Kasa/GN fit + tangent flat-wall exclusion ->
  chip-cam::selection::vertical_wall (NEW submodule)         shared BRepEdges/BRepLoops/RenderMesh/pick_triangles)
    -> ExtractedFeature25D::VerticalWall                          │
       (planar | convex/concave cylinder | extruded NURBS)        ▼ (5 invariants: model, transform, compose, brep, UI/CLI)
        │                                                   Canonical CadDocument.{faces, loops, edges, render_mesh}
        ▼                                                         │
  chip-cam::strategies::pocket2d::{mod, strategies,               ├──► GUI Entity Inspector, CLI inspect, MCP summarize
    leads, vertical_wall, tests} + boundary_preview.rs            ├──► Fast 2.5D CAM (Facing, Pocket2D, Contour2D, DrillBore)
    -> exact stock half-space + convex tangent overrun            └──► Synergy: STL rounded bar -> p52-m2 vertical-face pocket!
       + part Z-slab anti-gouge subtraction
```

---

## Verified LOC Headroom Guardrails (`HEAD = fdc09275` / `v0.51.0`)

Every touched or newly created `.rs` file MUST remain strictly `<= 2,500` LOC (preferring `< 2,000` LOC when splitting):

| File | Verified LOC (`fdc09275`) | Headroom to `2,500` | Phase 52 Structural Action |
| :--- | ---: | ---: | :--- |
| `crates/chip-cam/src/strategies/pocket2d.rs` | `2,406` | **`94`** | **MUST split in `p52-m2`** into `crates/chip-cam/src/strategies/pocket2d/{mod.rs,strategies.rs,leads.rs,vertical_wall.rs,tests.rs}` (each `< 1,200` LOC) |
| `crates/chip-mcp/src/executor/project_cad.rs` | `2,143` | `357` | Keep `< 2,250` LOC in `p52-m4`; add concise STL feature-summary inspection fields or factor helpers if needed |
| `crates/chip-cam/src/selection/brep.rs` | `2,063` | `437` | Owned solely by `p52-m3` (~25-LOC fallback in `try_extract_exact_brep_outer_silhouette`); `p52-m2` keeps `brep.rs` **untouched** by placing vertical-wall logic in `selection/vertical_wall.rs` |
| `crates/chip-gui/src/app/pane_behavior.rs` | `1,943` | `557` | Safe headroom; surface extracted mesh feature metadata in Entity Inspector (`p52-m4`) |
| `crates/chip-cam/src/boundary_preview.rs` | `1,547` | `953` | Safe headroom; reuse `resolve_vertical_wall_pocket_regions` for live vertical-face pocket preview (`p52-m2`) |
| `crates/chip-cam/src/strategies/vcarve.rs` | `1,395` | `1,105` | Safe headroom; fix exact first-segment start in `emit_flat_clamped_vcarve_region` (`p52-m1`) |
| `crates/chip-cad/src/compose.rs` | `1,359` | `1,141` | Safe headroom; preserve and remap segmented mesh features across multi-model, patterned, and mirrored Setups (`p52-m3`) |
| `crates/chip-cad/src/transform.rs` | `1,245` | `1,255` | Safe headroom; guard raw-mesh branch with `&& self.faces.is_empty()` so segmented features survive `ModelTransform` (`p52-m3`) |
| `crates/chip-cl/src/toolpath.rs` | `1,205` | `1,295` | Safe headroom; tighten `emit_polyline_2d_z_interp` gap to `1e-7`, linearize micro/huge-R arcs, add explicit full-circle guard (`p52-m1`) |
| `crates/chip-post/src/emitter.rs` | `1,169` | `1,331` | Safe headroom; wire dialect-aware `G91.1`/`G90.1` header emission & arc safety profile hooks (`p52-m1`) |
| `crates/chip-geom2d/src/offset.rs` | `1,098` | `1,402` | Safe headroom; clamp huge-R (`> 5000 mm`), micro-chord, and micro-sagitta arcs to `Line` (`p52-m1`) |
| `crates/chip-math/src/geom2d.rs` | `1,020` | `1,480` | Safe headroom; guard `signed_sweep_rad` against accidental `TAU` promotion (`p52-m1`) |
| `crates/chip-cam/src/avoid_regions.rs` | `997` | `1,503` | Safe headroom; `p52-m1` touches lines `857–872` (clipped arc degeneration) and `p52-m2` touches line `473` (`VerticalWall` match arm) — ~400 lines apart |
| `crates/chip-gui/src/panels/operation_inspector/geometry_tab.rs` | `820` | `1,680` | Safe headroom; update face-selection tooltip and `VerticalWall` readout (`p52-m2`) |
| `crates/chip-cad/src/model.rs` | `697` | `1,803` | Safe headroom; prevent `build_wcs_tri_mesh` triangle double-counting when segmented `pick_triangles` coexist with `self.meshes` (`p52-m3`) |
| `crates/chip-post/src/profile.rs` | `652` | `1,848` | Safe headroom; add `allow_arcs`, `min_arc_chord_mm`, `min_arc_radius_mm`, `max_arc_radius_mm`, `emit_arc_ijk_mode_code` (`p52-m1`) |
| `crates/chip-cam/src/selection/mod.rs` | `595` | `1,905` | Safe headroom; declare `mod vertical_wall;`, add `ExtractedFeature25D::VerticalWall`, wire fallback extraction (`p52-m2`) |
| `crates/chip-cam/src/validation.rs` | `582` | `1,918` | Safe headroom; accept `VerticalWall` in pocket validation and emit explicit unsupported-orientation error for sloped faces (`p52-m2`) |
| `crates/chip-cad/src/mesh/mod.rs` | `550` | `1,950` | Safe headroom; keep compact by placing segmentation in new submodules `mesh/{features,cylinder_fit,loops}.rs` (`p52-m3`) |
| `crates/chip-post/src/cycles_arcs.rs` | `517` | `1,983` | Safe headroom; quantized `f64`+`f32` verification, automatic `G1` fallback, `175°` R-cap, `G19` fix (`p52-m1`) |
| `crates/chip-cli/src/commands/inspect.rs` | `515` | `1,985` | Safe headroom; expose extracted mesh planar/hole/boss/edge counts & details in text and JSON output (`p52-m4`) |
| `crates/chip-sketch/src/heal_chain.rs` | `492` | `2,008` | Safe headroom; re-fit arc center on `snap_segment_end` mutation (`p52-m1`) |
| `crates/chip-post/src/modal.rs` | `320` | `2,180` | Safe headroom; track `last_emitted_pos_mm` for quantization-exact endpoint comparison (`p52-m1`) |
| `crates/chip-gcode/src/arcs.rs` | `314` | `2,186` | Safe headroom; tighten `RADIUS_WARN_TOL_MM = 0.005 mm`, add `f32` wraparound, excessive-radius, and implicit full-circle diagnostics (`p52-m1`) |
| `crates/chip-sketch/src/curve_fit.rs` | `233` | `2,267` | Safe headroom; lower max biarc radius to `2000 mm` and degenerate flat micro-arcs (`p52-m1`) |

---

## 3-Wave Execution Topology & Disjoint Ownership Matrix

```text
main (v0.51.0 / fdc09275 — Phase 52 planning baseline + 24 incoming @ignore scenarios)
 │
 ├── Wave 1 (3 Parallel Worktrees — clean crate/file boundaries):
 │    ├── p52-m1 (chip-post, posts/*.post.toml, chip-cl, chip-math, chip-geom2d, chip-sketch,
 │    │           chip-gcode, chip-cam::{vcarve.rs, avoid_regions.rs:857-872})
 │    ├── p52-m2 (chip-cam::{selection/{mod,vertical_wall}.rs, strategies/pocket2d/*,
 │    │           boundary_preview.rs, validation.rs, avoid_regions.rs:473},
 │    │           chip-gui::panels/operation_inspector/geometry_tab.rs)
 │    │           [lands linearly after p52-m1; zero overlap on selection/brep.rs]
 │    └── p52-m3 (chip-cad::{mesh/{mod,features,cylinder_fit,loops}.rs, model.rs,
 │                transform.rs, compose.rs}, chip-cam::selection/brep.rs:1302)
 │
 ├── Wave 2 (1 Integration Worktree after Wave 1 merges):
 │    └── p52-m4 (chip-gui::app/pane_behavior.rs, chip-cli::commands/inspect.rs,
 │                chip-mcp::executor/project_cad.rs, end-to-end 2.5D STL CAM &
 │                STL rounded-bar + p52-m2 vertical-face open-pocket synergy tests)
 │
 └── Wave 3 (Convergence — 4-Driver BDD Parity, Single-Pass Coverage & Step-Graph Refresh, Spec Sync, & Gate):
      └── p52-m5 (wire & untag all 24 incoming @ignore scenarios across all 4 drivers,
                  p52_negative_tests.rs, 17/17 honesty_guards at 0 allowlists,
                  single-pass bdd_coverage.py + parallel --seed-offset 1 --seeds 2,
                  docs/bdd-coverage.json + docs/progression.html + docs/bdd-step-graph.html --check,
                  specs sync, full streamlined AGENTS.md §4 verification gate)
```

| Milestone | Wave | Branch / Worktree | Owned Crates & Primary Files |
| :--- | :---: | :--- | :--- |
| `p52-m1` | 1 | `phase-52-m1` / `../ChipCutter-wt-p52-m1` | `chip-post/src/{cycles_arcs,modal,emitter,profile}.rs`, `posts/*.post.toml`, `chip-cl/src/toolpath.rs`, `chip-math/src/geom2d.rs`, `chip-geom2d/src/offset.rs`, `chip-sketch/src/{curve_fit,heal_chain}.rs`, `chip-gcode/src/arcs.rs`, `chip-cam/src/{strategies/vcarve.rs,avoid_regions.rs[L857-L872]}`, `chip-post/tests/arc_firmware_oracle.rs`, `chip-cam/tests/vcarve_arc_torture.rs` |
| `p52-m2` | 1 | `phase-52-m2` / `../ChipCutter-wt-p52-m2` | `chip-cam/src/selection/{mod.rs,vertical_wall.rs}`, `chip-cam/src/strategies/pocket2d/{mod,strategies,leads,vertical_wall,tests}.rs` (replacing monolithic `pocket2d.rs`), `chip-cam/src/{boundary_preview.rs,validation.rs,avoid_regions.rs[L473]}`, `chip-gui/src/panels/operation_inspector/geometry_tab.rs` |
| `p52-m3` | 1 | `phase-52-m3` / `../ChipCutter-wt-p52-m3` | `chip-cad/src/mesh/{mod,features,cylinder_fit,loops}.rs`, `chip-cad/src/{model,transform,compose}.rs`, `chip-cam/src/selection/brep.rs[L1302]`, `chip-cad/tests/mesh_25d_features.rs` |
| `p52-m4` | 2 | `phase-52-m4` / `../ChipCutter-wt-p52-m4` | `chip-gui/src/app/pane_behavior.rs`, `chip-cli/src/commands/inspect.rs`, `chip-mcp/src/executor/project_cad.rs`, `chip-cam/tests/mesh_25d_cam_synergy.rs` |
| `p52-m5` | 3 | `phase-52-m5` / `../ChipCutter-wt-p52-m5` | `behavior/` (untag 3 new `.feature` files), `crates/chip-bdd/` (driver/step bindings + `p52_negative_tests.rs`), `docs/{bdd-coverage.json,progression.html,progression-analysis.md,bdd-step-graph.html}`, `scripts/update_progression.py`, `specs/{02,05,07,08,09,10,12,13}` |

> **Clean Rebasing Note (`avoid_regions.rs` & `selection/brep.rs`):** `selection/brep.rs` is owned **exclusively** by `p52-m3` (`p52-m2` isolates all vertical-wall extraction in `selection/vertical_wall.rs`). On `avoid_regions.rs`, `p52-m1` modifies only the segment clipper (`L857–L872`) while `p52-m2` adds only the `VerticalWall` match arm (`L473`)—400 lines apart—so landing `p52-m1` first yields a trivial zero-conflict rebase for `p52-m2`.

---

## Baseline (`v0.51.0`) vs. Phase 52 Targets

| Metric | Verified `v0.51.0` Baseline (`fdc09275`) | Phase 52 Target (`p52-m5`) |
| :--- | :--- | :--- |
| V-Carve posted arc safety across dialects & units | Non-360° micro-arcs quantize to `q_start == q_end` (cutting 360° crop circles on GRBL/Smoothieware/LinuxCNC); huge-R arcs hit `f32` `5e-7f` wraparound; `IJK` drift causes Error 33; `G91.1` omitted on LinuxCNC/grblHAL; `chip-gcode` tolerance is `0.05 mm` | **Zero crop-circle or Error 33 anomalies** across `carvera`, `grbl`, `grblhal_atc`, and `linuxcnc` in `G21`/`G20`; faithful `f32` firmware oracle green; `G91.1` emitted only on supporting dialects; `chip-gcode` enforces `0.005 mm` + `f32` wraparound/implicit-full-circle diagnostics |
| Single vertical-face open pocketing | Requires a horizontal planar face or closed XY sketch loop; selecting a vertical planar or cylindrical bar-end face fails with `FaceNotHorizontalInWcs`; `pocket2d.rs` at `2,406` LOC (`94` LOC headroom) | **Single vertical planar, convex cylindrical, concave cylindrical, or vertical NURBS face** opens cleanly against stock across `ContourParallel`, `ZigZag`, and `Adaptive2D` with live viewport preview, zero corner cusps, zero gouges, and modular `pocket2d/` (`< 1,200` LOC per file) |
| STL / triangle-mesh 2.5D feature extraction | Imported STL meshes expose raw triangles only (3D surfacing only; zero selectable planar faces, cylindrical holes/bosses, or exact outer silhouettes) | **Pure-Rust auto-segmentation** populates canonical `CadDocument` faces/loops/edges/holes/bosses/pick geometry surviving transforms, patterns, and mirrors—supporting fast 2.5D CAM (`Facing`, `Pocket2D`, `Contour2D`, `DrillBore`), STL rounded-bar open pockets, and GUI/CLI/MCP inspection |
| Active BDD scenarios (`behavior/`) | `1,368` Active across `139` `.feature` files (`0` `@ignore`, `0` `@disabled`, `0` NYS) | **`1,392` Active across `142` `.feature` files** (`+24` incoming scenarios wired & untagged across all 4 drivers, `0` `@ignore`, `0` `@disabled`, `0` NYS) |
| Static Honesty Guards (`honesty_guards/`) | `17 / 17` passing (`0` allowlists) | **`17 / 17` passing (`0` allowlists)** |
| Production `.rs` file size ceiling (`<= 2,500` LOC) | `0` files `> 2,500` LOC (`pocket2d.rs` at `2,406` LOC) | **`0` files `> 2,500` LOC** (`pocket2d.rs` decomposed into `< 1,200`-LOC submodules) |
| External Rust dependencies (`cargo deny check`) | `0` new deps | **`0` new external Rust dependencies** |

---

## Incoming `@ignore` BDD Scenario Inventory (`24` Expanded Scenarios Across `3` New Files)

All incoming scenarios are authored with `@ignore` at the Phase 52 planning baseline, strictly follow every requirement in [`behavior/RULES.md`](../../behavior/RULES.md) (defined personas, randomized `$<name>` scenario variables, `Scenario Outline:` matrices, monotonic `Given* -> When+ -> Then+`, single-target `When`, atomic current-state `Then`, `<= 12` setup lines, zero vague phrasing, zero internal implementation jargon), and pass **`17 / 17` `honesty_guards`** with **`0` allowlists** from Day 1:

| Feature File | Persona | Blocks | Expanded `@ignore` Scenarios | Primary Implementation Milestones |
| :--- | :--- | ---: | ---: | :--- |
| [`behavior/post/vcarve_arc_integrity.feature`](../../behavior/post/vcarve_arc_integrity.feature) | CNC Machinist | 4 | `11` | `p52-m1`, wired in `p52-m5` |
| [`behavior/cam/open_pocket_vertical_face.feature`](../../behavior/cam/open_pocket_vertical_face.feature) | CNC Machinist | 4 | `6` | `p52-m2`, wired in `p52-m5` |
| [`behavior/cad/mesh_25d_feature_extraction.feature`](../../behavior/cad/mesh_25d_feature_extraction.feature) | CNC Machinist | 4 | `7` | `p52-m3` & `p52-m4`, wired in `p52-m5` |
| **Total** | | **12** | **`24`** | All untagged to `0` `@ignore` in `p52-m5` |

---

## Milestones

### Milestone p52-m1 — V-Carve Arc Integrity & 4-Layer Post Crop-Circle Guards ([`001-vcarve-arc-post-guards.md`](001-vcarve-arc-post-guards.md))
- Eliminate all five confirmed physical-machine crop-circle and Error 33 root causes across `chip-post`, `posts/*.post.toml`, `chip-cl`, `chip-math`, `chip-geom2d`, `chip-sketch`, `chip-cam`, and `chip-gcode`.
- Add `ModalState::last_emitted_pos_mm`, configurable `PostProfile` arc safety bounds and `emit_arc_ijk_mode_code`, quantization-exact `f64` + `f32` GRBL/Smoothieware verification with automatic `G1` linearization fallback, `175°` `R`-mode cap, `G19` plane fix, dialect-aware `G91.1` headers (`linuxcnc*` & `grblhal*` only), and `chip-gcode` `0.005 mm` radius-mismatch plus `f32` wraparound / implicit full-circle diagnostics—backed by a faithful GRBL 1.1 + Smoothieware `f32` firmware oracle and curved TTF/SVG V-Carve torture matrix.

### Milestone p52-m2 — Open-Pocket from Single Vertical Face & `pocket2d` Decomposition ([`002-open-pocket-vertical-face.md`](002-open-pocket-vertical-face.md))
- Decompose the `2,406`-LOC `crates/chip-cam/src/strategies/pocket2d.rs` monolith into `crates/chip-cam/src/strategies/pocket2d/{mod,strategies,leads,vertical_wall,tests}.rs` and add `crates/chip-cam/src/selection/vertical_wall.rs` (`ExtractedFeature25D::VerticalWall`, zero `.chip.toml` schema change).
- Implement exact stock XY half-space partitioning for planar, convex cylindrical (with `open_shift` tangent overrun eliminating corner cusps), concave cylindrical (open notch mouth), and vertical NURBS walls with automatic `FromSelection` Top/Bottom Z inference, automatic part Z-slab anti-gouge subtraction, shared live `boundary_preview.rs` rendering, explicit non-vertical face rejection, and updated GUI Geometry tab tooltips/readouts.

### Milestone p52-m3 — STL / Mesh 2.5D Feature Extraction Core & CAD/CAM Invariants ([`003-mesh-25d-feature-extraction.md`](003-mesh-25d-feature-extraction.md))
- Implement a pure-Rust zero-dependency 5-stage triangle-mesh feature segmentation pipeline (`crates/chip-cad/src/mesh/{features,cylinder_fit,loops}.rs`) controlled by `MeshImportOptions::extract_features` (default `true`, `250,000`-triangle cap) detecting flat Z-planes, cylindrical holes and bosses (3×3 Jacobi normal-covariance axis refinement, Kåsa + 3-iteration Gauss-Newton circle fit, tangent flat-wall exclusion, cardinal axis snapping), shared `BRepEdge`s / `BRepLoop`s, `GeometricSignature`s, and per-face pick geometry.
- Fix four foundational CAD/CAM integration invariants: `build_wcs_tri_mesh` double-counting guard (`model.rs:679`), `CadDocument::transformed` feature preservation (`transform.rs:626`), `CadDocument::compose` multi-model/pattern/mirror feature & provenance remapping (`compose.rs:613,1042`), and `try_extract_exact_brep_outer_silhouette` fallback to `doc.faces` by `body_id` (`selection/brep.rs:1302`).

### Milestone p52-m4 — Mesh 2.5D GUI/CLI/MCP Surfaces & Vertical-Face STL Synergy ([`004-mesh-25d-surfaces-and-synergy.md`](004-mesh-25d-surfaces-and-synergy.md))
- Surface extracted STL/mesh planar faces, internal cylindrical holes, external bosses, and silhouette edges in the desktop GUI Entity Inspector (`pane_behavior.rs`), CLI `inspect` text and JSON output (`inspect.rs`), and MCP CAD summaries (`project_cad.rs`).
- Prove full end-to-end 2.5D CAM execution (`Facing`, `Pocket2D`, `Contour2D`, `DrillBore`, `ChamferTrace`, `ThreadMill`) directly on imported prismatic STL meshes plus end-to-end synergy between `p52-m2` and `p52-m3` (selecting the detected convex cylindrical end face of an imported STL rounded bar for a zero-gouge open 2D pocket).

### Milestone p52-m5 — 4-Driver BDD Parity, Single-Pass Coverage & Step-Graph Refresh, Spec Sync, & Release Gate ([`005-bdd-parity-and-gate.md`](005-bdd-parity-and-gate.md))
- Wire and untag all `24` incoming Phase 52 `@ignore` scenarios across all 4 drivers (`InProcess`, `CLI`, `GUI`, `MCP`), add deterministic negative-assertion unit tests (`crates/chip-bdd/src/p52_negative_tests.rs`), and verify `17/17` `honesty_guards` at `0` allowlists.
- Execute the streamlined single-pass verification pipeline introduced in Phase 51 (`--exclude chip-bdd -- --test-threads=4`, single-pass `scripts/bdd_coverage.py --update-ledger` for seed `0` + parallel `4t / prefix-partitioned` `bdd-report --seed-offset 1 --seeds 2` for seeds `1..3`, `scripts/generate_bdd_step_graph.py --check`, `docs/progression.html` & `docs/progression-analysis.md` refresh, and synchronized subsystem specifications).

---

## Phase Exit Criteria

- [x] All five confirmed V-Carve crop-circle / Error 33 root causes are eliminated across `chip-post`, `chip-cl`, `chip-math`, `chip-geom2d`, `chip-sketch`, `chip-cam`, and `chip-gcode`, verified by a faithful GRBL 1.1 + Smoothieware `f32` firmware oracle and curved TTF/SVG torture suite across `carvera`, `grbl`, `grblhal_atc`, and `linuxcnc` in both `G21` mm and `G20` inch (`p52-m1`).
- [x] `crates/chip-cam/src/strategies/pocket2d.rs` is decomposed into `pocket2d/{mod,strategies,leads,vertical_wall,tests}.rs` (every file `< 1,200` LOC), and selecting a single vertical planar, convex cylindrical, concave cylindrical, or vertical extruded NURBS face produces gouge-free, cusp-free open 2D Pocket / 2D Adaptive toolpaths and live viewport previews with automatic Z-height inference and explicit sloped-face rejection (`p52-m2`).
- [x] Pure-Rust zero-dependency STL/mesh 2.5D feature extraction populates canonical `CadDocument` planar faces, cylindrical holes, external bosses, and exact outer silhouettes surviving `build_wcs_tri_mesh`, `CadDocument::transformed`, `CadDocument::compose`, and `chip-sim::cad_adapter` without triangle double-counting, exposed across GUI Entity Inspector, CLI `inspect`, and MCP summaries, and verified end-to-end across 2.5D strategies plus STL rounded-bar vertical-face open pocketing (`p52-m3`, `p52-m4`, plus segmented-mesh `chip-sim::cad_adapter` fix in `p52-m5`).
- [x] All `24` incoming Phase 52 `@ignore` scenarios across `3` new `.feature` files are wired and untagged across all 4 drivers (`1,392` Active across `142` `.feature` files; `3,884/3,884` per seed = `11,652/11,652` across 3 seeds; `0` `@ignore`, `0` `@disabled`, `0` `Not Yet Supported`), backed by `14` deterministic negative-assertion verifiers in `crates/chip-bdd/src/p52_negative_tests.rs` and `17/17` `honesty_guards` at `0` allowlists (`p52-m5`).
- [x] The streamlined single-pass verification gate passes cleanly on tagged `v0.52.0` (`34a2d7b0`: `cargo fmt`, dual `cargo clippy`, dual `cargo deny`, `WGPU_BACKEND=vulkan cargo test --locked --workspace --exclude chip-bdd -- --test-threads=4` [`1,086` passed, `0` failed, `1` ignored], `chip-bdd` unit [`372` passed] / meta [`4` passed] / `honesty_guards` [`17/17`, `0` allowlists], `scripts/check_release_diff.py --base bb7783e4` [`NON_CODE_RELEASE_BUMP`], single-pass `scripts/bdd_coverage.py --update-ledger` [`Core 18: 80.56% L / 60.24% B`; `All 20: 80.61% L / 60.11% B`; `5/5` dedup proofs, `0` double-counting, `17` history entries], zero-duplicate-seed-0 `bdd-report --driver all --seed-offset 1 --seeds 2 --fail-on-unsupported --fail-on-ignored` [`11,652/11,652` across 3 seeds], `scripts/update_progression.py --check-step-stats-parity --check-coverage-ledger` [`606/2,246 = 26.98%`, `3.09×`, `441` templates], `scripts/generate_bdd_step_graph.py --check`, `90/90` Python unit tests), with `<= 2,500` LOC across every `.rs` file, `0` new external Rust crates, and synchronized specifications (`p52-m5`, `v0.52.0`).
