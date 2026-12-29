# 01 — System Architecture & Workspace Design

## Architectural Principles
1. **UI-Agnostic Core, Feature-Gated GPU Compute, & Safety Lints:** All CAD loading, spatial BVH indexing, exact 2D geometry, 2D sketch/vector processing, volumetric stock kernels, coordinate transforms, toolpath generation, simulation, and post-processing live in standalone Rust 2024 library crates with zero `egui` dependency. `chip-stock`, `chip-sim`, and `chip-project` remain 100% pure-CPU by default (zero `wgpu` dependency), exposing an optional `gpu-compute` feature (`dep:wgpu` + `dep:pollster` in `chip-stock`, propagated through `chip-sim` and `chip-project`, and enabled by default in `chip-cli` and `chip-gui`, including `chip-gui`'s `flatpak-portal` feature) that automatically falls back to exact CPU execution whenever no compute adapter is available. Both the desktop GUI (`chip-gui`) and headless CLI (`chipcutter`) consume the exact same engine, and workspace lints enforce `unsafe_code = "deny"`, `clippy::unwrap_used = "deny"`, and `clippy::expect_used = "deny"` across all crates (with a single localized `#[allow(unsafe_code)]` in `chip-gui/src/linux_gsettings.rs` for Rust 2024 process-startup `std::env::set_var`).
2. **Canonical `f64` Millimeter Kernel:** Every internal coordinate, vector, tolerance, arc radius, and feedrate (`mm/min`) is stored and computed in `f64` millimeters. Unit conversion happens strictly at UI display/input boundaries, DXF/SVG/mesh import boundaries, and post-processor emission (`G20` vs `G21`).
3. **True Arc Preservation & Typed CL Boundary:** 2D boundaries, Bézier biarc fits (`kurbo`), parallel offsets (`cavalier_contours` via `chip-geom2d`), trochoidal peel arcs, helical bores, helical thread mills, and lead-ins preserve analytic line and circular arc segments (`ArcPolyline2D`) all the way through the typed `ClEvent` Cutter Location IR (`chip-cam` never emits G-code strings) so controllers receive smooth `G2`/`G3` moves via `chip-post`.
4. **CAD-Agnostic Strategy & Stock Boundaries:** `CadKernel` isolates `monstertruck-*` strictly inside `chip-cad` (with `monstertruck-modeling` isolated in `chip-fixtures` for synthetic test/sample geometry). `chip-cam` 2.5D strategies operate exclusively on canonical WCS `ExtractedFeature25D` geometry—never directly on 3D `CadDocument` topology—allowing 3D STEP B-Rep selections and 2D `chip-sketch` vector/text entities to share identical machining algorithms. Likewise, `chip-stock` volumetric stock kernels depend only on `chip-math`, `chip-bvh`, and lean core `chip-tools` (zero `chip-cad`, `chip-cam`, `chip-machines`, `dirs`, `zip`, or `serde_json` dependency), enabling `chip-cam` to consume `TriDexelStock` directly for multi-setup (`G54` → `G55`) and in-setup indexed rotary 3D rest carryover without creating a `chip-cam` ↔ `chip-sim` runtime cycle (`chip-sim` is a `dev-dependency` of `chip-cam` for test verification only). Typed Cutter Location IR (`ClEvent`, `GeneratedToolpath`, `ToolpathBuilder`, `WorkOffsetSlot`, `RotaryUnwindMode`) lives in lightweight `chip-cl`, completely severing `chip-post` from `chip-cam` and the CAD/geometry stack.
5. **GPU-Compute Flat Data Layouts, Device Isolation, & Direct GPU Stock Rendering:** Spatial BVH nodes (`FlatBvhNode` 32-byte `Pod`, `GpuTriangle` 48-byte `Pod` in `chip-bvh`), volumetric stock buffers (flat fixed-`K = 4` `FlatDexelSpan` pools with rare overflow side-table in `TriDexelStock`, stock-local `f32` heightfield/cylindrical grids, `u32` operation provenance tags in `chip-stock`), and simulation mesh vertices (`SimColoredVertex` `#[repr(C)] bytemuck::Pod`) use tightly-packed GPU-compatible layouts. `chip-sim` drives stock updates through the batched `SimStockBackend` trait (`CpuExactBackend` and optional `gpu-compute` `WgpuComputeBackend`), while `chip-stock::gpu` exposes raw read-only `GpuStockBufferSnapshot` buffer handles with zero viewport shaders or quad-packing logic. To keep `eframe`'s presentation `wgpu::Device` strictly main-thread-only (preventing `Surface::configure` resize timeouts), background compute sweeps run on an isolated headless `GpuSimContext::shared_headless()`, while `chip-gui` (`viewport/sim_gpu_render/` + `viewport/tool_mesh.rs`) owns viewport GPU stock/cutter presentation and consumes `SimStockRenderSource`:
   - `SimStockRenderSource::GpuGrid { revision, handle, stock_model, color_mode, mesh_skinning }` uploads flat stock snapshots onto the main-thread presentation `GpuSimContext::from_shared` via `chip-gui`'s `GpuStockRenderHandle::from_simulated_stock` (zero CPU mesh tessellation) and renders Heightfield/Cylindrical grids procedurally in WGSL vertex shaders and Tri-Dexel surfaces via GPU compute `viewport/sim_gpu_render/tridexel_emit.wgsl` → compact 32-byte `PackedTriDexelQuad` + `draw_indirect` (co-located directly alongside `viewport/shaders.wgsl`), with `< 0.1 ms` `SimStockVisualUniformsGpu` updates (and `< 0.3 ms` Tri-Dexel GPU re-emission) on color mode, `±tol` Error Heatmap, or crease-preserving `mesh_skinning` changes.
   - `SimStockRenderSource::CpuMesh { revision, mesh, stock_model }` uploads CPU-tessellated meshes via `GrowableSimIndexedMeshGpu` (reusable vertex/index `GrowableGpuBuffer` pools) with GPU `stock_model` rotary transforms when running `CpuExactBackend`.
6. **Explicit Dirty-State, DAG Computation, & Non-Blocking UI:** Document edits mutate lightweight parametric specs instantly via headless `chip-project::mutations` (enabling 100-step `< 1 ms` coalescing Undo/Redo via `UndoHistory` with zero idle document clones) and mark dependent operations—including downstream `FromPrecedingOperations` rest consumers and multi-setup / indexed rotary `TriDexelStock` carryover consumers—`Dirty`. Heavy toolpath generation runs only on explicit user action (`Ctrl+G` or CLI `build`) over a `rayon` thread pool with `Arc<AtomicBool>` cancellation tokens, and interactive simulation stock scrubbing/remeshing runs on a coalescing background `StockRemeshWorker` off the `egui` UI thread.
7. **Permissive Dependency Hygiene & Read-Only Built-In Presets:** Enforced via `cargo-deny` (`deny.toml` allows `MIT`, `MIT-0`, `Apache-2.0`, `Apache-2.0 WITH LLVM-exception`, `BSD-2-Clause`, `BSD-3-Clause`, `ISC`, `Zlib`, `MPL-2.0`, `Unicode-3.0`, `Unicode-DFS-2016`, `CC0-1.0`, `BSL-1.0`, `0BSD`, plus the `epaint_default_fonts` font exception `OFL-1.1` / `Ubuntu-font-1.0`; `GPL`/`LGPL`/`AGPL` and wildcard dependencies are denied, and workspace unmaintained advisories are checked). Compiled-in machine definitions (`chip-machines`) and post-processor profiles (`chip-post`) are strictly read-only and share unified `PresetStore` user-config storage (`chip-tools/user-config`) so they cannot be shadowed by project or user files and application upgrades update them cleanly; user customizations live in OS user config space (`dirs::config_dir()/chipcutter/`).

---

## Cargo Workspace Layout (21 Crates)
```text
ChipCutter/
├── Cargo.toml                  # Workspace root, lints, & shared dependency versions (21 crates, Rust 2024)
├── deny.toml                   # License, wildcard, & advisory enforcement
├── BACKLOG.md                  # Standalone unscheduled future-phase backlog
├── PLANNING.md                 # Roadmap, backlog, & per-phase plan conventions
├── specs/                      # Living design specifications (incl. concise `10-roadmap.md` phase index)
├── plans/                      # Per-phase directories (`pXXX-<short-name>/000-overview.md` + `NNN-<short-name>.md` milestone plans)
├── posts/                      # 8 built-in TOML post-processor profiles (grbl, grbl_rotary_wrap, grblhal_atc, grblhal_4axis, carvera, carvera_4axis, linuxcnc, linuxcnc_4axis)
├── machines/                   # 7 built-in TOML machine definitions (generic, milo-1.5, milo-2.0, voron-cascade, carvera, carvera-air, carvera-z1)
└── crates/
    ├── chip-math/              # Canonical f64 mm units, tolerances, RigidFrame3, 2D/3D geometry, binary grid contours, cycle-time formatting, expression parser
    ├── chip-mesh-io/           # UI-agnostic triangle mesh codecs: binary/ASCII STL parse & binary STL encode, Wavefront OBJ, zip-slip-hardened 3MF OPC archives
    ├── chip-bvh/               # Pure flat-array binary SAH BVH (FlatBvhNode/GpuTriangle Pod), TriMesh3D, Z-slab clipping, SegmentBvh spatial queries
    ├── chip-geom2d/            # Pure exact 2D arc-polyline offsetting, RegionSet2D booleans/sweeps/nesting, Voronoi medial axis, triangulation, marching squares, convex hull, RDP
    ├── chip-tools/             # 10 CutterGeometry variants, AnalyticCutterEnvelope, ToolAssemblyEnvelope, thread tables, SFM/chipload presets, workpiece materials, optional `user-config` PresetStore & `fusion-import`
    ├── chip-machines/          # MachineDefinition, kinematics/spindle/travel/rotary specs, 7 built-in machines, OS user machine preset storage
    ├── chip-cl/                # Typed Cutter Location IR (ClEvent, GeneratedToolpath, ToolpathBuilder, WorkOffsetSlot, RotaryUnwindMode) — zero CAD/CAM dependency
    ├── chip-fixtures/          # Synthetic STEP/STL/OBJ/3MF/DXF/SVG sample & test geometry generators (`monstertruck-modeling` isolated here)
    ├── chip-cad/               # CadKernel trait, `monstertruck` STEP + periodic-seam loader, mesh welding & topology (`chip-mesh-io`), unified model loader, ModelTransform, B-Rep topology & measurement, BVH picking, rematch
    ├── chip-sketch/            # 2D Sketch Layers, parametric shapes, DXF/SVG importers, gap-healing, TrueType (`skrifa`) & Hershey text, snapping
    ├── chip-stock/             # Pure volumetric stock kernels (HeightfieldStock, TriDexelStock + rigid transfer, CylindricalStock), GPU BVH/metrics/compute sweeps & raw buffer snapshots, SimStockBackend
    ├── chip-cam/               # Setups, WCS, 18 strategies (2.5D, 3D Surface, Undercut/Deburr, ThreadMill, 4-Axis Rotary), boundary preview, 3D workholding & fixture avoidance, cutting physics & machinability advisor, reach analysis, strategy validation, feed optimization
    ├── chip-sim/               # Simulation driver, SimProgressTracker, stage timing, trapezoidal timeline, CAD target adapters, 6-rule verifier (incl. FixtureCollision)
    ├── chip-post/              # 8 built-in + user TOML post profiles, modal state machine, rotary G93/G94/unwind math, swapped-axis wrap, quadrant-arc/drill expansion, comment sanitization (depends on `chip-cl`, zero `chip-cam` dep)
    ├── chip-gcode/             # Pure-Rust UI-agnostic RS274NGC/GRBL/LinuxCNC/Fanuc/Haas standalone G-code backplot parser -> canonical `chip-cl` segments + 1-based line provenance + structured header hints (depends only on `chip-cl`, `chip-math`, `chip-tools`, `serde`, `thiserror`)
    ├── chip-project/           # `.chip.toml` (schema_version = 3, auto-migrating v1/v2) & `.chipz` archives, multi-model/multi-body Setup CAD composition, standalone G-code backplot orchestrator (`backplot`), headless mutations & Flip-Jig/Soft-Jaw wizards, associative reload, multi-setup/rotary carryover pipeline, DAG JobDispatcher, ToolpathCache, UndoHistory
    ├── chip-demos/             # Declarative SampleCatalog / SampleId registry and all built-in tutorial & sample project builders
    ├── chip-mcp/               # UI-agnostic MCP 2025-03-26 / 2024-11-05 JSON-RPC 2.0 core, stdio & hardened Streamable HTTP transports, shared McpBackend & 49-tool / 7-resource / 2-template / 4-prompt CAM catalog (incl. `setup_set_part_pose` & `verify_gcode`, zero new external deps)
    ├── chip-cli/               # Headless CLI binary (`chipcutter`, 26 subcommands incl. `verify-gcode` & `mcp`, multi-model/part placement flags, clap docgen parity, default `gpu-compute` with CPU fallback)
    ├── chip-gui/               # `eframe` + `wgpu` + `egui_tiles` desktop app (`gtk3` + `gpu-compute` default, `flatpak-portal`), multi-part Setup gizmos & isolated `GCodeBackplot` mode, ViewportRenderer, GPU stock emit & 3D cutter presentation (`viewport/sim_gpu_render/`, `viewport/tool_mesh.rs`), off-thread StockRemeshWorker, `prefs.toml`, headless `--capture-*`, opt-in embedded MCP server (+9 live GUI tools & `chipcutter://gui/state`)
    └── chip-bdd/               # Internal 3-driver Gherkin BDD test harness (`InProcess`, `CLI`, `GUI`, `publish = false`)
```

**Feature Flags:**
- `chip-tools`: `default = []`, `user-config = ["dep:dirs"]`, `fusion-import = ["dep:serde_json", "dep:zip"]`
- `chip-stock`: `default = []`, `gpu-compute = ["dep:wgpu", "dep:pollster"]`
- `chip-sim`: `default = []`, `gpu-compute = ["chip-stock/gpu-compute"]`
- `chip-project`: `default = []`, `gpu-compute = ["chip-sim/gpu-compute"]`
- `chip-mcp`: `default = []`, `gpu-compute = ["chip-sim/gpu-compute", "chip-project/gpu-compute"]`
- `chip-cli`: `default = ["gpu-compute"]`, `gpu-compute = ["chip-sim/gpu-compute", "chip-project/gpu-compute", "chip-mcp/gpu-compute"]`
- `chip-gui`: `default = ["gtk3", "gpu-compute"]`, `gtk3 = ["rfd/gtk3"]`, `flatpak-portal = ["rfd/xdg-portal", "rfd/wayland", "gpu-compute"]`, `gpu-compute = ["chip-stock/gpu-compute", "chip-sim/gpu-compute", "chip-project/gpu-compute", "chip-mcp/gpu-compute"]`

---

## Layered Crate Architecture
```mermaid
flowchart TB
    subgraph L7["Layer 7 — Applications"]
        GUI["chip-gui\nDesktop App (eframe / egui / wgpu · GPU Stock/Cutter Presentation)"]
        CLI["chip-cli\nHeadless CLI (chipcutter)"]
    end

    subgraph L6["Layer 6 — Protocol & Automation"]
        MCP["chip-mcp\nMCP 2025-03-26 · stdio & Streamable HTTP · Shared McpBackend"]
    end

    subgraph L55["Layer 5.5 — Samples & Tutorials"]
        DEMOS["chip-demos\nSampleCatalog · Built-In Project Builders"]
    end

    subgraph L5["Layer 5 — Project & Pipeline Orchestration"]
        PROJECT["chip-project\n.chip.toml / .chipz · Multi-Part Composition · Backplot · Mutations · Wizards · JobDispatcher · Cache · UndoHistory · Reload"]
    end

    subgraph L4["Layer 4 — Simulation, Post-Processing, & G-Code Backplot"]
        SIM["chip-sim\nSimulation Driver · 6-Rule Verifier · Timeline"]
        POST["chip-post\n.post.toml Profiles · G-Code Emitter (NO chip-cam dep)"]
        GCODE["chip-gcode\nStandalone G-Code Parser -> chip-cl (NO chip-cam / UI dep)"]
    end

    subgraph L3["Layer 3 — CAM Toolpath Engine"]
        CAM["chip-cam\nSetups · WCS · 18 Strategies · Boundary Preview · Physics & Advisor · Fixtures · Keep-Outs"]
    end

    subgraph L2["Layer 2 — Domain Geometry, Volumetric Stock, CL IR, & Machines"]
        CAD["chip-cad\nSTEP / STL / OBJ / 3MF · B-Rep · Measurement"]
        SKETCH["chip-sketch\n2D Sketches · DXF / SVG · Text"]
        STOCK["chip-stock\nHeightfield · Tri-Dexel · Cylindrical"]
        CL["chip-cl\nClEvent · Toolpath · WorkOffsetSlot"]
        MACHINES["chip-machines\n7 Built-In Machines · User Storage"]
    end

    subgraph L1["Layer 1 — Spatial, 2D Kernel, Mesh Codecs, Tooling Primitives, & Raw Fixtures"]
        BVH["chip-bvh\nFlat SAH BVH · TriMesh3D"]
        GEOM2D["chip-geom2d\nExact 2D Offsets · Booleans · Triangulation"]
        MESHIO["chip-mesh-io\nSTL · OBJ · 3MF Codecs"]
        TOOLS["chip-tools\nCutters · Envelopes · Threads · Materials"]
        FIXTURES["chip-fixtures\nSynthetic STEP / Mesh / Vector Generators"]
    end

    subgraph L0["Layer 0 — Foundation"]
        MATH["chip-math\nCanonical f64 mm · Units · RigidFrame3 · ArcPolyline2D · Expressions"]
    end

    GUI --> MCP
    GUI --> DEMOS
    GUI --> PROJECT
    GUI --> STOCK
    CLI --> MCP
    CLI --> DEMOS
    CLI --> PROJECT

    MCP --> DEMOS
    MCP --> PROJECT

    DEMOS --> PROJECT
    DEMOS --> FIXTURES

    PROJECT --> SIM
    PROJECT --> POST
    PROJECT --> GCODE
    PROJECT --> MACHINES

    SIM --> CAM
    SIM --> STOCK
    SIM --> CL
    SIM --> MACHINES

    POST --> CL
    POST --> TOOLS

    GCODE --> CL
    GCODE --> TOOLS

    CAM --> CAD
    CAM --> SKETCH
    CAM --> STOCK
    CAM --> CL
    CAM --> MACHINES

    CAD --> BVH
    CAD --> MESHIO
    SKETCH --> GEOM2D
    STOCK --> BVH
    STOCK --> TOOLS
    CL --> TOOLS
    MACHINES --> TOOLS
    FIXTURES --> MESHIO
    FIXTURES --> MATH

    BVH --> MATH
    GEOM2D --> MATH
    MESHIO --> MATH
    TOOLS --> MATH
```
> **Dependency Rule:** Components may only depend on components in **strictly lower layers** (never on peers in the same layer or components in higher layers). Arrows above indicate the primary layer progression; higher layers may also import types directly from any lower layer (for example, `chip-cam` and `chip-gui` also depend directly on `chip-math` and `chip-tools`). Both `chip-post` and `chip-gcode` are strictly UI-agnostic Layer 4 peers depending only on `chip-cl`, `chip-tools`, and `chip-math` (zero `chip-cam` or CAD dependency; `chip-gcode` uses `chip-post` solely as a `[dev-dependency]` for round-trip tests); `chip-cam` uses `chip-sim` strictly as a `[dev-dependency]` for verification tests, and core crates use `chip-fixtures` strictly as a `[dev-dependency]` (no runtime cycles).

---

## End-to-End Data Pipeline
```mermaid
flowchart LR
    STEP["STEP / STL / OBJ / 3MF"] --> CAD["chip-cad + chip-bvh: BRep / TriMesh3D + Flat SAH BVH"]
    VEC["DXF / SVG / 2D Sketch / Text"] --> SKETCH["chip-sketch + chip-geom2d: SketchLayer + Gap-Heal + Biarc Fit"]
    CAD --> SETUP["Setup: WCS, Stock, Fixtures, Rotary, & Carryover"]
    SKETCH --> SETUP
    SETUP --> SEL["Unified B-Rep, Mesh, & 2D Sketch Selection"]
    SEL --> FEAT["ExtractedFeature25D / SurfaceMesh3D"]
    TOOLS["chip-tools: Tool + AnalyticCutterEnvelope + Machine"] --> OP["chip-cam: 18 Strategies (2.5D / 3D / Undercut / ThreadMill / 4-Axis) + Fixture Routing"]
    FEAT --> OP
    OP --> TP["Toolpath IR (Rapids, Linear, Helical/Planar/Trochoidal Arcs, Rotary)"]
    TP --> SIM["chip-sim + chip-stock: SimStockBackend (CpuExact / WgpuCompute) & 6-Rule Verifier"]
    SIM --> RENDER["chip-gui: Headless GPU / CPU Worker -> SimStockRenderSource (GpuGrid / CpuMesh) -> wgpu"]
    TP --> CL["Typed ClEvent IR Stream"]
    CL --> POST["chip-post: .post.toml Profile -> .nc / .ngc"]
```

---

## Units, Precision, & Expression Engine (`chip-math`)
- **Internal Storage:**
  - Length: `f64` (`1.0 == 1.0 mm`)
  - Angle: `f64` radians internally, degrees in serialized TOML and UI
  - Linear Feed: `f64` (`mm/min`)
  - Spindle Speed: `f64` (`RPM`)
- **Geometric Tolerances:**
  - Analytic B-Rep surface/curve classification (`ANALYTIC_CLASSIFY_TOL_MM`): `1e-5 mm` (`0.01 µm`)
  - Curve chaining / coincidence epsilon (`COINCIDENCE_TOL_MM`): `1e-4 mm` (`0.1 µm`)
  - DXF/SVG import gap-healing join tolerance: configurable per import, default `0.05 mm`
  - Bézier-to-biarc / toolpath arc fitting tolerance (`DEFAULT_ARC_FIT_TOL_MM`): configurable, default `0.01 mm` (`0.0004 in`)
  - 3D viewport tessellation chord tolerance (`DEFAULT_TESS_CHORD_TOL_MM`): default `0.02 mm` (visual + ray-picking mesh only)
- **Inline Expression & Mixed-Unit Evaluator (`chip-math::expr`):**
  - Parameter fields (`ParamLength`) store both the optional raw user expression string (e.g., `"1/4 in"`, `"tool_d * 0.2"`, `"stock_x / 2"`) and the resolved `f64` millimeter value.
  - Supported expression unit suffixes:
    - Length: `mm` (`millimeter`/`millimeters`), `cm` (`centimeter`/`centimeters`), `m` (`meter`/`meters`), `um` (`micron`/`microns`), `in` / `"` (`inch`/`inches`), `mil` / `mils` / `thou` (`0.0254 mm`)
    - Angle: `deg` (`degree`/`degrees`), `rad` (`radian`/`radians`)
  - Built-in constant & functions: `pi`, `abs`, `sqrt`, `sin`, `cos`, `tan`, `min`, `max` (guarded by `MAX_EXPR_DEPTH = 64` and `MAX_EXPR_TOKENS = 4_096`).
  - Feedrate (`mm/min` ↔ `ipm`), surface speed (`m/min` ↔ `SFM`), and chipload (`mm/tooth` ↔ `in/tooth`) unit conversions are handled by `DisplayUnit` at UI display/input, import, and post-processor boundaries.
  - Scoped variables available per operation (`EvalContext`):
    - Tool scope: `tool_d` (diameter), `tool_r` (radius), `flute_len`, `flutes`, `tip_angle` (radians)
    - Setup scope: `stock_x`, `stock_y`, `stock_z`, `model_top_z`, `model_bottom_z`, plus `rotary_radius` and `rotary_clearance_r` when 4th-axis rotary mode is enabled
    - Feature scope: `feature_top_z`, `feature_bottom_z`, `hole_d`

---

## Persistence, Bundles, & User Configuration
- **Project Manifest (`.chip.toml`):** Deterministic TOML (`ProjectDocument`, `schema_version = 3`, with lossless auto-migration from `schema_version = 1` and `2`). Stores lightweight parametric references, embedded tool snapshots, `ModelEntry` items (`ModelRole::Part` vs. `ModelRole::Fixture`, optional `unit_override` for meshes, non-destructive `ModelTransform`), `SketchLayer`s, and `Setup`s (WCS, stock, 3D workholding fixtures, rotary config, `carryover_from_setup_id`, operations) with zero embedded binary meshes.
- **Portable Archives (`.chipz`):** Zip-slip-hardened, deterministic ZIP bundles (`MAX_CHIPZ_UNPACK_BYTES = 256 MiB`, `MAX_CHIPZ_ENTRIES = 1_024`) containing `project.chip.toml`, `models/*` (STEP/STL/OBJ/3MF target parts and fixtures), `vectors/*` (DXF/SVG sources), `fonts/*` (custom TTF/OTF files), custom `posts/*.post.toml`, and custom `machines/*.machine.toml`.
- **OS User Configuration Space (`dirs::config_dir()/chipcutter/`):**
  - `prefs.toml` — cross-session `chip-gui` preferences (`theme`, `default_units`, `default_machine_id`, camera/orbit presets, simulation engine/resolution/backend/`sim_mesh_skinning`, docking shares, recent files).
  - `default.tools.toml` — global `chip-tools` library.
  - `machines/*.machine.toml` — user-cloned or imported custom machine definitions (never shadowing built-in machine IDs).
  - `posts/*.post.toml` — user custom post-processor profiles (never shadowing built-in post IDs).

---

## Command-Based Core Architecture & Compile-Time Encapsulation (`ProjectSession`)
- **Single Authoritative Mutation & Query Boundary (`crates/chip-project/src/{session.rs, commands/, query/}`):** `ProjectSession` privately owns `ProjectDocument` alongside `UndoHistory` and exposes read-only `doc(&self) -> &ProjectDocument`, `undo()` / `redo()`, transactional `execute(&mut self, cmd: ProjectCommand) -> Result<CommandOutcome, CommandError>`, context-aware `execute_with_context(&mut self, cmd: ProjectCommand, ctx: &QueryContext<'_>) -> Result<CommandOutcome, CommandError>` (keeping `ProjectCommand` 100% `Serialize + Deserialize` while borrowing caller-loaded `CadDocument` maps, `ToolLibrary`, `CustomFontMap`, `reload_topo`, and `project_dir` when needed), unified lifecycle/persistence constructors (`ProjectSession::{create_new, load_from_path, save_to_path, save_to_writer, replace_document, into_parts, from_parts}`), runtime status & filtered generation APIs (`reconcile_runtime_statuses`, `set_operation_runtime_status`, `dispatch_operations`, `poll_dispatcher_events`, `generate_blocking_filtered`, `generate_blocking_with_parts_filtered`), and the parallel read-only query boundary `query(&self, query: ProjectQuery, ctx: &QueryContext<'_>) -> Result<QueryOutcome, QueryError>`. All transitional mutable escape hatches (`ProjectSession::{legacy_doc_mut, legacy_doc_and_history_mut, legacy_history_mut}`, `ProjectTab::legacy_doc*_mut`, and `ChipCutterApp::project_mut()`) are **permanently deleted at compile time**.
- **Modular `commands/` Layout & Migrated Commands (`85` Typed `ProjectCommand` Variants):** `crates/chip-project/src/commands/{mod,dispatch,lifecycle,setup_config,keepout,op_config,workholding,workholding_helpers,placement,project_tools,sketches,models,outcome,tests,workholding_tests,placement_tests,project_tools_tests,sketches_tests,models_tests}.rs` implements all `85` serde-serializable `ProjectCommand` variants executed exclusively through `ProjectSession::execute` / `execute_with_context` across Desktop GUI (`ProjectTab.doc_session`), CLI (one-shot sessions), and MCP (`McpSessionState.session` and the embedded GUI MCP bridge via `McpSessionExecutor::execute_tool_in_session`):
  - **Setup & Operation Lifecycle (`10`):** `AddSetup` (with optional `explicit_id` and `post_profile`), `DuplicateSetup`, `RemoveSetup`, `ReorderSetup`, `RenameSetup`, `AddOperation` (with optional `explicit_id` and `tool_id`), `DuplicateOperation`, `RemoveOperation`, `ReorderOperation`, `SetOperationSuppressed`.
  - **Setup Configuration (`6`):** `ConfigureSetupWcs`, `ConfigureSetupStock`, `ConfigureSetupRotary`, `SetSetupPostProfile`, `SetSetupCarryover`, `ConfigureSetupFixturePin`.
  - **Shared & Per-Operation Keep-Out / Avoid Regions (`8`):** `CreateSharedAvoidRegion`, `UpdateSharedAvoidRegion`, `RemoveSharedAvoidRegion`, `ReorderAvoidRegion`, `PromoteLocalAvoidToShared`, `DetachSharedAvoidToLocal`, `SetOperationSharedAvoidLink`, `SetSetupSharedAvoidForAllOps`.
  - **Operation Config, Selections, Holding Tabs, Advisor, & Derived Presets (`7`):** `SetOperationBottomHeightWcs`, `UpdateOperationConfig`, `AssignOperationTool`, `UpdateOperationSelections`, `UpdateOperationHoldingTabs`, `ApplyMachinabilityAdvisorFix`, `MaterializeDerivedPresetForOperation`.
  - **Workholding Fixtures, Fixture Plate Hardware, & Wizards (`15`):** `AddFixture`, `UpdateFixture`, `RemoveFixture`, `DuplicateFixture`, `ReorderFixture`, `SetSetupAutoAvoidFixtures`, `AddPlateDowelPin`, `UpdatePlateDowelPin`, `AddPlateClamp`, `UpdatePlateClamp`, `RemovePlateHardware`, `AutoArrangePlateClamps`, `ApplyFlipJigWizard`, `ApplySoftJawWizard`, `ApplyFixturePlateWizard`.
  - **Part Placements, Model Pose, Arrange/Align, Patterns, & Sheet Nesting (`9`):** `SetSetupModelPose`, `SetSetupPartPlacement`, `SeedSetupPartPlacements`, `ArrangeSetupParts`, `AlignSetupParts`, `ApplyPartPattern`, `RemovePartPattern`, `NestSetupSheet`, `MigrateLegacyModelPose`.
  - **Project Properties, Tool Library, Material Presets, & Machine Swap (`11`):** `UpdateProjectProperties`, `ApplyMatchingMaterialPresets`, `SwapProjectMachine`, `AddProjectTool`, `UpdateProjectTool`, `DuplicateProjectTool`, `RemoveProjectTool`, `PruneUnusedProjectTools`, `SyncProjectTools`, `UpsertProjectToolPreset`, `RemoveProjectToolPreset`.
  - **2D Sketches, Typography, Vector Import, & Sketch Transforms (`13`):** `AddSketch`, `UpdateSketchMetadata`, `DuplicateSketch`, `RemoveSketch`, `ReorderSketch`, `AddSketchEntity`, `UpdateSketchEntity`, `MoveSketchEntity`, `DuplicateSketchEntity`, `RemoveSketchEntity`, `ReorderSketchEntity`, `TransformSketchLayer`, `RebuildSketches`.
  - **CAD Models, Transforms, Metadata, & Associative Reload (`6`):** `AddModel`, `ReplacePrimaryPartModel`, `RemoveModel`, `UpdateModelMetadata`, `TransformModel`, `ReloadModelCad`.
- **Typed Read-Only Query Boundary (`10` `ProjectQuery` Variants across `8` Modules in `crates/chip-project/src/query/`):** `InspectCadModel`, `MeasureCad`, `InspectSetup` (including `SetupRotaryInspection::chuck_u_{min,max}` and `SetupInspectionReport::fixture_plate_wcs_shift_xy_mm`), `InspectToolpathSummary`, `InspectToolpath` (including `ToolpathInspectionReport::longest_horizontal_rapid_wcs`), `QuerySimulationMetrics`, `ProbeSimulatedStock`, `MeasureSetupClearances`, `InspectSketch`, and `InspectToolProfile` borrow caller-supplied runtime artifacts via `QueryContext<'_>` (loaded `CadDocument` map, `ToolpathCache`, per-setup `SetupSimulationResult` map, global `ToolLibrary`, `CustomFontMap`, `reload_topo`, `project_dir`) alongside read-only `ProjectSession` reach-analysis, sketch-region extraction, and override-simulation helpers (`evaluate_setup_reach`, `extract_sketch_regions`, `simulate_setup_with_override`) and `ResolvedBoundary2D::{nominal_bounds_xy, effective_bounds_xy}` in `chip-cam`, serving deterministic `Serialize`/`Deserialize` inspection and measurement reports identically across GUI, CLI, MCP, and BDD with zero duplicated stock probers and zero internal geometric/simulation peeks.
- **Machine Setup / Global Library Command Sessions & Load-Time Drift Detection (`p60-m4`):** User/global Tool Library (`chip-tools::ToolLibraryCommand` / `ToolLibrarySession`), Machine Definitions (`chip-machines::MachineLibraryCommand` / `MachineLibrarySession`), and Post Profiles (`chip-post::PostProfileCommand` / `PostProfileSession`) operate through typed command sessions across GUI, CLI, and MCP with uniform built-in read-only protection, validation, and atomic persistence. `chip-project::detect_machine_library_drift(project, global_tools, active_machine)` preserves project-local copy semantics on load, surfacing a `ModalShell` `Re-Sync from Machine Setup` vs. `Keep Project Values` prompt in Desktop GUI and explicit non-destructive drift telemetry in CLI/MCP.
- **Canonical Report DTOs & Enforced Crate Boundaries (`p60-m1`, `p60-m2`):** Cross-surface JSON reporting (`GenerateReportJson`, `ClExportBundle`, `BuildSummaryJson`, `AdvisorFixReportJson`, `VerifyGcodeReportJson`, `ProjectSimReportJson`) is unified under `crates/chip-project/src/reports/`. Crate boundaries are strictly enforced (`chip-post` free of `chip-machines`; `chip-bdd` free of `monstertruck-*`, consuming synthetic parametric STEP fixtures via `chip-fixtures/src/step/parametric.rs`).
- **Compile-Time Encapsulation Lockout (`0 / 0 / 0 / 0` Direct Sites Across All 4 Surfaces) & Mechanical Guard (`6/6` Tests):** All `79` migrated `chip-project` command and runtime helpers (`8` lifecycle + `14` Core CAM editing + `23` workholding/plate/wizard + `12` placement/pattern/nesting + `6` project/tool/swap + `7` sketch + `4` model/reload/machine-defaults/tool-sort + `5` runtime reconciliation/dispatch/blocking-generation helpers: `77` uniquely-named entries in `LOCKED_COMMAND_HELPERS` plus compile-time `pub(crate)`-only `ProjectDocument::tool_mut`, `ProjectDocument::sort_tools_deterministically`, and `JobDispatcher::dispatch_operations`) are restricted to `pub(crate)` and removed from `chip_project`'s public API, and `BddWorld` privately owns `session: Option<ProjectSession>` and `sim_results` (`BddDriver::resolve_setup` deleted). `crates/chip-project/tests/command_encapsulation_guard.rs` (`6/6` tests) mechanically enforces:
  1. `0` references to any locked helper anywhere outside `crates/chip-project/`.
  2. `0` direct `.setups.{push,remove}(`, `.operations.{push,remove}(`, `.avoid_regions.{push,remove,insert}(`, `.fixtures.{push,remove,insert}(`, `.part_placements.{push,remove}(`, `.part_patterns.{push,remove}(`, `.sketches.{push,remove,insert}(`, `.entities.{push,remove,insert,retain}(`, project `.tools.{push,remove,retain}(`, `.models.{push,remove,insert,retain}(`, or `.suppressed =` mutations in production `chip-gui`, `chip-cli`, or `chip-mcp` code (`NON_LIFECYCLE_ALLOWLIST = &[]`).
  3. **`0 / 0 / 0 / 0`** ceilings over `legacy_doc_mut()`, `legacy_doc_and_history_mut()`, `&mut ProjectDocument`, and `let mut proj` across production `chip-gui`, `chip-cli`, and `chip-mcp` (`100.0%` front-end command encapsulation).
  4. **4th-Surface BDD Zero-Peek & Zero-Direct-Mutation Lock (`bdd_surface_has_zero_direct_peeks_or_project_mut`):** `0` `world_project_mut`, `0` `internal_peeks` (`world.sim_results`, `sample_stock_z(`, `ray_intersect(`, `toolpath_cache.get_for_operation`, `.segments_wcs`, `cad_doc.aabb_mm`, `.resolve_with_sketches(`, `.exact_aabb(`, `radius_at_z(`), and `0` locked-lifecycle helper references across all production `crates/chip-bdd/src/{steps,driver}/` (`100.0%` 4-surface Command/Query routing across GUI, CLI, MCP, and BDD).
  5. **Workspace-Wide Escape-Hatch Deletion (`legacy_escape_hatches_and_project_mut_deleted_workspace_wide`):** `0` reintroductions of `legacy_doc_mut`, `legacy_doc_and_history_mut`, `legacy_history_mut`, `.project_mut(` / `fn project_mut(`, or `simulate_setup_with_options_headless` anywhere under `crates/`.
  6. **Single-Prober Invariant (`zero_duplicated_simulated_stock_probers_outside_stock_and_sim`):** `0` duplicated simulated-stock prober definitions (`fn probe_tridexel_ray`, `fn probe_heightfield_ray`, `fn evaluate_rotary_u_zones`, `fn verify_setup_tabs`) anywhere outside `crates/chip-stock/` and `crates/chip-sim/`.

---

## Concurrency, DAG Ordering, & Non-Blocking Remeshing Model
- **UI Thread (`chip-gui`):** Never runs STEP/STL/OBJ/3MF/DXF/SVG parsing, tessellation, polygon offsetting, Voronoi construction, simulation sweeps, or interactive stock remeshing synchronously.
- **Background Worker Pool & Content-Addressed Cache (`chip-project`):** `rayon` thread pool managed by a central `JobDispatcher` communicating over `crossbeam-channel` with epoch guards, `Arc<AtomicBool>` cancellation tokens, and `GenerationProgressSnapshot` reporting. `ToolpathCache` keys every generated toolpath by a deterministic SHA-256 `OperationInputHash` over CAD revision, model hashes, Setup WCS/stock/heights/fixtures, sketches, primary + secondary `clearing_tool`, operation parameters, recursive upstream rest hashes, and carryover digests.
- **Topological DAG Execution:**
  - Independent operations within a Setup generate concurrently across `rayon` workers.
  - Operations using `RestMachiningMode::FromPrecedingOperations` (or two-stage V-Carve flat-endmill + V-bit clearing) execute in topological dependency waves after their upstream roughing toolpaths complete and expose their 2D swept coverage polygons.
  - Multi-setup carryover (`Setup::carryover_from_setup_id`) and in-setup indexed rotary carryover automatically wait for upstream toolpaths, simulate the upstream state into a `TriDexelStock` (`compute_setup_carryover_stock` / `compute_in_setup_carryover_stock`, transferring across Setup WCS frames via `chip-stock/src/tridexel/transfer.rs`), and feed the resulting stock into downstream 3D rest operations.
  - If the user modifies an operation (or any upstream rest/carryover dependency) while generating, `cancel_stale_jobs` aborts obsolete in-flight work and returns affected operations to `Dirty`.
- **Coalescing Off-Thread Stock Scrubbing & Direct GPU Rendering (`chip-gui`):**
  - `panels/simulation/worker.rs` (`StockRemeshWorker`) owns the mutable playback state on a dedicated background worker thread: either an isolated headless compute `WgpuComputeBackend` (`GpuSimContext::shared_headless()`) + VRAM-bounded `GpuCheckpointCache` (when GPU compute is active) or a CPU `SimulatedStock` (`Heightfield`, `TriDexel`, or `Cylindrical`). Full-setup background simulations likewise run on `GpuSimContext::shared_headless()`, keeping `eframe`'s presentation `wgpu::Device` strictly main-thread-only.
  - Rapid interactive timeline scrubs coalesce via a latest-wins pending slot so stale intermediate frames are skipped without blocking `egui` frames:
    - **GPU Direct Path (`SimStockRenderSource::GpuGrid`):** The worker restores GPU checkpoints via `copy_buffer_to_buffer`, dispatches only the short tail-delta sweep on the headless compute device, and publishes a flat `StockRemeshPayload::GpuStockSnapshot(Arc<SimulatedStock>)` to the UI thread. The UI thread uploads those flat buffers onto the presentation device (`GpuSimContext::from_shared`) via `GpuStockRenderHandle::from_simulated_stock` (zero CPU mesh tessellation), rendered by `SimGpuStockRenderer` using procedural vertex-displaced WGSL pipelines (Heightfield / Cylindrical) or indirect-draw `tridexel_emit.wgsl` 32-byte `PackedTriDexelQuad` buffers—with instant `< 0.1 ms` WGSL visual uniform updates (and `< 0.3 ms` Tri-Dexel GPU re-emission) when toggling `color_mode`, `±tol` Error Heatmap, or `mesh_skinning`.
    - **CPU Exact Path (`SimStockRenderSource::CpuMesh`):** The worker publishes monotonic `StockRemeshPayload::CpuMesh(Arc<SimStockMesh>)` updates uploaded via `GrowableSimIndexedMeshGpu` (`GrowableGpuBuffer` vertex/index pools), while rotary angle-only air slews update `stock_model` on the GPU with zero CPU re-tessellation.
  - Headless `--capture-*` screenshot automation uses a deterministic synchronous flush (`resolve_viewport_visuals_sync` + `flush_remesh_sync` + `device.poll(wgpu::PollType::wait_indefinitely())`) so captured frames never render blank or lagged stock.

---

## Core Third-Party Crate Selection
| Responsibility | Crate(s) | License |
|---|---|---|
| GUI Shell, Docking, & Dialogs | `eframe`, `egui`, `egui-wgpu`, `egui_tiles`, `rfd`, `winit` (Linux X11) | MIT / Apache-2.0 |
| 3D GPU Rendering, Compute, & Imaging | `wgpu`, `bytemuck`, `glam`, `pollster`, `image` (PNG) | MIT / Apache-2.0 / Zlib |
| STEP & B-Rep Kernel | `monstertruck-io` (`step`), `monstertruck-modeling`, `monstertruck-meshing`, `monstertruck-topology` | Apache-2.0 |
| 2D Vector, Bézier, & Typography | `dxf` (DXF), `usvg` (SVG), `kurbo` (Bézier/biarc), `skrifa` (TTF/OTF) | MIT / Apache-2.0 |
| 2D Offsetting & Medial Axis (`chip-geom2d`) | `cavalier_contours` (arc-aware booleans/offsets), `boostvoronoi` (segment Voronoi) | MIT / Apache-2.0 / BSL-1.0 |
| Spatial Queries, Hashing, & Packaging | `chip-bvh` (flat SAH BVH), `rstar` (2D sketch R-tree), `sha2`, `zip`, `dirs` | MIT / Apache-2.0 |
| Serialization, Parallelism, Errors, & CLI | `serde`, `toml`, `serde_json`, `rayon`, `crossbeam-channel`, `clap`, `thiserror`, `tracing`, `tracing-subscriber` | MIT / Apache-2.0 |
