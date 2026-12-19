# 10 — Implementation Roadmap

High-level index of ChipCutter's completed and planned development phases. Detailed per-phase breakdowns and milestone plans live in [`../plans/`](../plans/) (see [`PLANNING.md`](../PLANNING.md) for layout and authoring conventions), and unscheduled future ideas live in [`BACKLOG.md`](../BACKLOG.md).

---

## [Phase 1 — Core 2.5D STEP-to-GCode Engine](../plans/p001-core-25d-step-engine/000-overview.md) *(Completed — M1–M5)*

Delivered ChipCutter's foundational offline 3D STEP-to-G-code 2.5D CAM pipeline across five vertical-slice milestones, including the `monstertruck` B-Rep kernel, canonical `f64` millimeter units/expressions, and a 3D `wgpu` viewport. Added multi-setup WCS, feature picking, tool libraries, Undo/Redo, five core 2.5D machining strategies, Z-dexel heightmap simulation with crash verification, and configurable GRBL/LinuxCNC post-processors. Closed with associative STEP revision reload, portable `.chipz` bundles, and the headless `chipcutter` CLI.

## [Phase 2 — Adaptive Roughing, Rest Machining, 2D Sketches/Vectors, Typography, & V-Carving](../plans/p002-adaptive-sketches-and-vcarve/000-overview.md) *(Completed — M6–M9)*

Extended the CAM engine with constant-engagement 2D adaptive/trochoidal roughing and exact 2.5D rest machining across DAG-ordered upstream toolpaths. Introduced `chip-sketch` for standalone pure-2D jobs and associative face sketches, including DXF/SVG vector import, parametric 2D shapes, and TrueType/Hershey CAM typography. Added Voronoi medial-axis 3D V-carving with flat-bottom endmill clearance and mated male V-inlay generation.

## [Phase 3 — UI Polish & Usability](../plans/p003-ui-polish-usability/000-overview.md) *(Completed — M10–M12)*

Focused on desktop ergonomics and visual consistency across `chip-gui` while keeping all core CAM and geometry crates UI-agnostic. Introduced a centralized Dark/Light design system, procedural vector iconography, two-column inspector grids, and expression UX with variable completion. Added interactive 3D viewport picking guidance HUDs, the Welcome Gallery, a fuzzy Command Palette, and cross-session user preferences.

## [Phase 4 — Illustrated Toolpath Strategy Tutorials](../plans/p004-toolpath-strategy-tutorials/000-overview.md) *(Completed — M13–M15)*

Established ChipCutter's repeatable headless screenshot pipeline and tutorial framework alongside focused single-purpose starter `.step` assets. Authored a complete Getting Started guide and illustrated step-by-step tutorials for core 2.5D strategies (Facing, Contour, Pocket, and Drilling/Boring). Completed coverage with advanced guides for Adaptive roughing, Rest machining, Chamfer/Trace, V-Carving/V-Inlays, and simulation verification.

## [Phase 5 — 3-Axis Surface Milling, Mesh Support, & 4th-Axis Rotary Milling](../plans/p005-3axis-mesh-and-rotary/000-overview.md) *(Completed — M16–M21)*

Expanded ChipCutter beyond 2.5D prismatic CAM with STL/OBJ/3MF triangle mesh import, a BVH surface kernel, and `schema_version = 3` project support. Delivered full 3-axis sculpted surface milling (3D Adaptive, Waterline, Parallel Raster, Constant-Scallop, and Pencil cleanup) alongside 4th-axis rotary kinematics, cylindrical stock verification, and rotary post-processors. Implemented 2-linear+rotary wrapping, indexed `3+1` multi-face milling, and full simultaneous 4-axis machining.

## [Phase 6 — Deep-Dive 3-Axis, 4th-Axis, & Production Workflow Tutorials](../plans/p006-3axis-rotary-workflow-tutorials/000-overview.md) *(Completed — M22–M24)*

Brought every 3-axis surface milling strategy and 4th-axis rotary mode up to the same illustrated, step-by-step tutorial standard as the core 2.5D guides. Added dedicated deep-dive tutorials covering cylindrical wrapping, indexed `3+1` machining, and simultaneous 4-axis milling with focused starter models and verified CLI equivalents. Rounded out the curriculum with production workflow guides for Pure-2D DXF/SVG routing, associative STEP reload, and portable `.chipz` bundling.

## [Phase 7 — GitHub Releases & Cross-Platform Distribution](../plans/p007-cross-platform-releases/000-overview.md) *(Completed — M25–M28)*

Automated cross-platform continuous integration and tag-driven GitHub Releases with unified SHA-256 checksum manifests so machinists can install prebuilt binaries without compiling from source. Packaged sandboxed Linux Flatpak bundles alongside standalone CLI archives, Windows MSI installers and portable ZIPs, and macOS Universal2 `.dmg` app bundles. Added release documentation and platform installation instructions across the repository.

## [Phase 8 — Machine Definitions & Per-Machine Tool Libraries](../plans/p008-machine-definitions-and-tools/000-overview.md) *(Completed — M29–M31)*

Introduced first-class `.machine.toml` Machine Definitions capturing physical travel envelopes, spindle RPM/power limits, kinematics, default post-processors, rotary options, and starter tool sets. Shipped read-only built-in profiles for Generic, Millennium Machines Milo v1.5 (LDO Kit), and Makera Carvera Air backed by upgrade-safe user configuration cloning. Delivered the Machine Manager GUI and CLI management commands with non-blocking travel and spindle diagnostics.

## [Phase 9 — Security Hardening & Safe Untrusted-File Handling](../plans/p009-security-and-input-hardening/000-overview.md) *(Completed — M32–M34)*

Hardened ChipCutter against untrusted external files across `.chipz` bundles, `.chip.toml` projects, `.post.toml`/`.machine.toml` profiles, Fusion 360 `.tools` archives, `.3mf` meshes, and `.dxf` drawings. Added post-processor integrity checks, safe output path confinement, G-code comment injection defense, and zip-slip/parser DoS resource caps. Tightened CI/CD release workflows with least-privilege permissions, immutable action pinning, and semver packaging validation.

## [Phase 10 — Model Orientation, Positioning, Scaling, & Setup Alignment](../plans/p010-model-orientation-and-scaling/000-overview.md) *(Completed — M35–M37)*

Delivered non-destructive `ModelTransform` operations (rotate, lay flat, scale, and translate) for imported STEP solids and triangle meshes while preserving exact `f64` geometry and associative `Ctrl+R` reload. Built interactive positioning and scaling controls in the desktop GUI alongside mesh import orientation and Setup WCS alignment refinements. Published an illustrated tutorial demonstrating model orientation, scaling, and multi-setup alignment end-to-end.

## [Phase 11 — Tri-Dexel Volumetric CAM Simulation & Quantitative Error-Volume Metrics](../plans/p011-tridexel-sim-and-metrics/000-overview.md) *(Completed — M38–M40)*

Introduced a true 3D Tri-Dexel volumetric stock simulation engine alongside the existing Z-dexel heightmap and cylindrical rotary simulators. Added quantitative stock-vs-target error metrology—reporting excess/gouge volumes, RMS/MAE deviation, signed bias, P95/P99 percentiles, in-tolerance surface percentage, and diverging 3D error heatmaps. Exposed engine selection and an Error-Metrics Dashboard in the GUI and CLI, backed by an illustrated metrology tutorial.

## [Phase 12 — GUI Polish, Consistent Panel UX, Unsaved-Changes Guard, & Illustrated Sample Gallery](../plans/p012-panel-ux-sample-gallery/000-overview.md) *(Completed — M41–M43)*

Standardized panel usability across `chip-gui` with unified collapsible cards, strict two-column inspector grids, and consistent visibility/active controls. Added universal control tooltips, improved heatmap toggle and playback responsiveness, and implemented an unsaved-changes close guard. Shipped the illustrated Sample Projects Gallery documentation with rendered hero images and thumbnails.

## [Phase 13 — Expanded Machine Definitions & Helical Thread Milling](../plans/p013-expanded-machines-thread-milling/000-overview.md) *(Completed — M44–M47)*

Expanded the built-in machine catalog with Makera Carvera, Makera Z1, Millennium Machines Milo v2.0, and Voron Cascade profiles. Implemented full end-to-end Helical Thread Milling with single-point and multi-form `ThreadMill` cutters, built-in ISO Metric and Unified UNC/UNF thread tables, internal/external helical arc-in/out toolpaths, and Tri-Dexel undercut simulation. Completed the feature with dedicated GUI controls, a built-in thread milling sample, golden verification, and an illustrated tutorial.

## [Phase 14 — Core Architecture Refactoring, Internal Algorithm Crates, & GPU-Compute Readiness](../plans/p014-core-crates-gpu-readiness/000-overview.md) *(Completed — M48–M51)*

Consolidated duplicated cutter-envelope and rotary simulation math into canonical shared abstractions and extracted three pure UI-agnostic algorithm crates (`chip-bvh`, `chip-geom2d`, and `chip-stock`). Replaced linear mesh raycasts with flat SAH BVHs, transitioned volumetric Tri-Dexel storage to GPU-ready flat fixed-`K` pools behind `SimStockBackend`, and broke the `chip-cam`/`chip-sim` dependency bottleneck for volumetric carryover. Split oversized modules and moved interactive stock remeshing off the `egui` UI thread.

## [Phase 15 — GPU-Accelerated Simulation (`wgpu` Compute) & Direct GPU Stock Rendering](../plans/p015-gpu-compute-stock-sim/000-overview.md) *(Completed — M52–M55)*

Built an optional `wgpu` Compute simulation backend (`gpu-compute`, zero new external dependencies) with transparent fallback to exact CPU execution when no compute adapter is present. Implemented WGSL compute sweepers for Heightfield, Cylindrical, and flat fixed-`K` Tri-Dexel stock plus GPU BVH distance and error-volume metrics. Added zero-readback direct GPU stock rendering and instant error-heatmap updates with CLI/GUI backend selectors and parity benchmarks.

## [Phase 16 — Toolpath Algorithm Quality & Engagement-Aware Feedrate Optimization](../plans/p016-toolpath-quality-feed-opt/000-overview.md) *(Completed — M56–M59)*

Used GPU-accelerated Ultra simulation metrology to systematically eliminate surface ridges, staircase lift artifacts, chord gouges, and uncut rest islands across 4th-axis rotary, 3-axis surface, and 2.5D toolpaths. Introduced engagement-aware feedrate optimization with sharp-corner lookahead deceleration, internal-arc perimeter-to-centerline scaling, and radial chip-thinning compensation. Locked in the improvements with a quantitative quality regression suite and sample visual verification.

## [Phase 17 — Shop-Floor Workholding, Fixture Collision Verification, & Multi-Setup Stock Carryover](../plans/p017-workholding-and-stock-carryover/000-overview.md) *(Completed — M60–M63)*

Added parametric 3D workholding fixtures (vises, toe clamps, spoilboards, and imported fixture meshes) with viewport rendering, automatic safe-rapid fixture avoidance, and Rule 6 `FixtureCollision` verification. Delivered multi-setup volumetric Tri-Dexel stock carryover (`G54` → `G55`) so downstream Op-2 operations machine only remaining stock accurately. Built guided Two-Sided Flip-Jig and Auto Soft-Jaw wizards alongside a built-in two-sided workholding sample.

## [Phase 18 — Expanded Machining Capabilities: 3D Edge Deburring & Undercut / Slot / T-Slot / Dovetail Milling](../plans/p018-deburring-and-undercut-milling/000-overview.md) *(Completed — M64–M67)*

Added relieved-neck `LollipopEndmill`, `SlotMill`, and `DovetailCutter` tool geometries with full CPU and GPU Tri-Dexel undercut simulation support. Implemented four new machining strategies: non-planar `Deburr3D` (including underside back-chamfering with inside-corner wall collision trimming), `SlotUndercut` (keyways and T-slots), `Dovetail`, and `Undercut3D` lollipop overhang finishing. Verified every strategy with a built-in showcase sample and end-to-end regression suite.

## [Phase 19 — Complete Feature Tutorials, Expanded Sample Projects, & Gallery Parity](../plans/p019-tutorials-and-gallery-parity/000-overview.md) *(Completed — M68–M71)*

Closed every sample, starter-asset, and tutorial gap across Phases 15–18 (plus `.svg` and `.3mf` import formats) so every shipped capability has a built-in sample and illustrated guide. Authored tutorials for GPU simulation and feedrate optimization, 3D edge deburring, and undercut/T-slot/dovetail/lollipop milling. Enforced full Sample Projects Gallery and documentation link parity with an automated verification gate.

## [Phase 20 — Overhang-Safe & Helical-Loft Toolpathing Across 3-Axis, 2.5D, Indexed `3+1`, & 4th-Axis Milling](../plans/p020-overhang-safe-loft-toolpaths/000-overview.md) *(Completed — M72–M75)*

Hardened 2.5D, 3-axis, indexed `3+1`, and 4th-axis strategies against overhanging, cantilevered, and continuously twisting helical geometry using full-assembly shank/holder collision envelopes. Added cross-angle volumetric carryover and swept slab excess masks for `Indexed3Plus1` rest machining alongside overhang-aware 3D finishing and swept soft-jaw silhouettes. Improved helical-loft 4th-axis rotary toolpath fidelity and locked in regression benchmarks.

## [Phase 21 — Workspace Decluttering, Settings Page, Streamlined Tool Management, & Simulation Mesh Skinning](../plans/p021-workspace-settings-mesh-skinning/000-overview.md) *(Completed — M76–M79)*

Decluttered the desktop workspace by consolidating preferences into a unified `Ctrl+,` Settings page (`prefs.toml`) and centering operation creation around a clearly highlighted Active Setup. Streamlined tool management with a single `"Tools"` toolbar entry, inline `Project Tools` controls, and an interactive Machine-Switch replacement dialog. Added crease-preserving simulation mesh skinning across both CPU and GPU rendering pipelines.

## [Phase 22 — Unified Cutting Area & Machining Boundary Controls Across Operations](../plans/p022-unified-machining-boundaries/000-overview.md) *(Completed — M80–M83)*

Unified how machinists constrain cutting regions across 3-axis, 4th-axis rotary, undercut/deburr, and 2.5D strategies inside a consistent `[Geometry]` tab. Replaced bounding-box approximations with true projected 2D model silhouettes, added `-U`/`+U` axial boundary and chuck-safety controls for rotary operations, and upgraded 2.5D Facing and Pocket/Adaptive cutting areas. Added live 3D viewport boundary previews so cutting zones are visible before generating toolpaths.

## [Phase 23 — Per-Operation Keep-Out Regions, Model Bounds, Sketch Quick-Select Polish, & Indexed 4th-Axis Auto-Rotate](../plans/p023-keepouts-and-indexed-autorotate/000-overview.md) *(Completed — M84–M86)*

Completed the cutting-area workflow by adding rectangular `Model Bounds` boundaries, auto-expanding 2D Sketch Quick-Select controls, and automatic viewport rotation so indexed `3+1` faces orient upright while editing. Introduced per-operation and project-shared Avoid / Keep-Out Regions (faces, sketch loops, and workholding fixtures) subtracted directly from cutting areas. Added a shared region manager and red-tinted 3D viewport keep-out overlays.

## [Phase 24 — UI Completeness & Inspector Parity](../plans/p024-ui-completeness-inspector-parity/000-overview.md) *(Completed — M87–M89)*

Audited and closed every backend-versus-GUI gap across `chip-cam`, `chip-tools`, `chip-project`, `chip-sketch`, `chip-post`, and `chip-sim`. Exposed full tool library CRUD, strategy/linking overrides, Setup/WCS/stock/workholding wizard parameters, and Machine Manager controls directly in the desktop inspectors without hand-editing TOML. Polished simulation controls, model/sketch editors, and multi-setup batch actions.

## [Phase 25 — Hierarchical Project Tree View, Procedural Icons, Context Menus, & Drag Reordering](../plans/p025-hierarchical-project-tree-view/000-overview.md) *(Completed — M90–M92)*

Replaced the flat CAM Browser card stack with a collapsible hierarchical Project Tree View rooted at the active project (`Models`, `Sketches`, `Keep-Out Regions`, `Project Tools`, and `Setups` → `Fixtures` & `Operations`). Added custom procedural vector icons, consistent right-click context menus for type-safe child creation, drag-and-drop operation reordering, and selection-driven right-panel editors. Refreshed workspace screenshots and synchronized documentation and tutorials.

## [Phase 26 — Physics-Backed Safety, Project Material, & Machinability Inspector](../plans/p026-physics-safety-machinability-advisor/000-overview.md) *(Completed — M93–M96)*

Brought cutting-physics safety and in-viewport geometry inspection into ChipCutter via a project-level Workpiece Material catalog and automatic preset matching. Built the physics-backed Machinability Advisor reporting MRR, torque-derated spindle load, radial force, tool tip deflection, bending safety factor, and stickout `L/D`, paired with atomic-Undo 1-click safe fixes and helical bore inner-arc compensation. Added the exact-`f64` click-to-measure (`M`) viewport tool and background-cached Reach / Min-R 3D heatmap.

## [Phase 27 — Workspace Architecture Refactoring, Clean Crate Boundaries, & De-Monolithing](../plans/p027-workspace-crate-boundary-refactor/000-overview.md) *(Completed — M97–M100)*

Refactored the Cargo workspace to eliminate duplicated geometry/envelope helpers, cross-crate misplacement, and heavyweight transitive dependencies. Extracted four focused crates (`chip-cl`, `chip-fixtures`, `chip-demos`, and `chip-machines`), severed `chip-post` from `chip-cam`/CAD dependencies, and separated GPU viewport presentation cleanly from core simulation crates. Decomposed oversized production files and inline test suites to improve build modularity.

## [Phase 28 — Full CLI ↔ GUI Feature Parity & Multi-Driver Behavioral Verification](../plans/p028-cli-gui-bdd-parity/000-overview.md) *(Completed — M101–M105)*

Brought the headless `chipcutter` CLI to complete non-visual feature parity with the desktop GUI by adding composable authoring nouns (`project`, `setup`, `sketch`, `op`, `keepout`, `workholding`) alongside inspection, advisor, reach, and profile management commands. Wired the full Gherkin behavioral catalog across all three `chip-bdd` drivers (`InProcessDriver`, `CliDriver`, and headless `GuiDriver`), driving `Not Yet Supported` down to zero. Locked parity permanently into CI with `bdd-report --driver all --fail-on-unsupported`.

## [Phase 29 — Modular Fixture Plates, Dowel-Pin Registration, & Probed-Pin WCS Workflows](../plans/p029-modular-fixture-plates-wcs/000-overview.md) *(Completed — M106–M110)*

Added parametric SMW-style metric and imperial modular fixture plates with grid-snapped dowel pins and low-profile bolt-down clamps across CAM, simulation, CLI, and GUI. Implemented probed dowel-pin WCS origins with reference-pin offset callouts, opt-in GRBL/LinuxCNC probe header macros, and a guided Vise-to-Fixture-Plate Dowel Flip Wizard. Verified the workflow across all three BDD drivers and shipped a built-in showcase sample and tutorial.

## [Phase 30 — Unified GUI Widget Primitives & Manager Search Polish](../plans/p030-unified-gui-widgets/000-overview.md) *(Completed — M111–M115)*

Standardized desktop UI layout and interaction across `chip-gui` using shared reusable primitives (`ModalShell`, `WorkholdingWizardShell`, `SplitPaneLayout`, unit-aware numeric inputs, and status badges) backed by headless layout-stability tests. Eliminated duplicated modal and inspector boilerplate across managers, right-hand panels, browser tree, and chrome. Added live search filtering to the Tool Library, Machine Manager, and Post Profile Inspector.

## [Phase 31 — STEP B-Rep Loading, Tessellation, & Indexing Performance Optimization](../plans/p031-step-loading-performance/000-overview.md) *(Completed — M116–M119)*

Eliminated quadratic vertex welding, redundant shell/mesh clones, wasted periodic UV projections, and single-threaded bottlenecks across ChipCutter's STEP loading pipeline with zero new external dependencies. Added analytic classification fast paths, parallel multi-shell tessellation, parallel BVH/picker construction, bounded-memory face-budgeted extraction, and Morton-indexed planar earcut triangulation. Preserved 100% deterministic entity IDs and `GeometricSignature`s while routing upstream diagnostics cleanly in-app.

## [Phase 32 — 4th-Axis Rotary Safety, Off-Axis Reach, Roughing Efficiency, & Metrology Hardening](../plans/p032-rotary-safety-offaxis-hardening/000-overview.md) *(Completed — M120–M123)*

Hardened 4th-axis rotary machining (`Rotary2Linear` and `Rotary4AxisSim`) for rectangular box stock and eccentric/off-axis geometries such as multi-throw crankshafts and cams. Added circumscribed box-stock corner roughing safety, off-axis lateral void probing for under-axis finishing, rotary-aware Machinability Advisor diagnostics, and aligned CL cycle-time estimation. Upgraded cylindrical simulation verification with part-window metrology while preserving centered-stock golden parity.

## [Phase 33 — Unified Global Material Catalog, Global Tool Library, & Tool Preset Alignment](../plans/p033-global-materials-and-tools/000-overview.md) *(Completed — M124–M127)*

Unified workpiece materials and cutting tools globally across all machines so machines designate preferred starter sets instead of isolating libraries, expanding the curated catalog to 13 built-in materials. Introduced canonical `material_id` preset linkage, `PresetMatchQuality` diagnostics, and dynamic `Auto (Derived)` physics-calculated cutting presets for any workpiece material. Harmonized built-in tool presets and unified the Material and Global Tool UX across GUI, CLI, Machinability Advisor, and all three BDD drivers.

## [Phase 34 — Per-Setup Model & Stock Orientation/Placement, 4th-Axis Rotary Fixtures, & Modular Fixture Plate Polish](../plans/p034-setup-orientation-rotary-fixtures/000-overview.md) *(Completed — M128–M131)*

Moved rigid 3D model orientation and placement to per-setup transforms (`Setup.model_transform`) and added matching arbitrary 3D stock orientation (`Setup.stock_transform`) with rotated OBB 27-point WCS datums and automatic Tri-Dexel promotion. Added built-in Carvera Air and Makera Z1 4th-axis rotary module collision fixtures, standardized Makera Z1 naming, and refined SMW 20mm staggered grids and balanced opposite-side clamp placement. Delivered a unified desktop Quick Orientation UX with full CLI and 3-driver BDD parity.

## [Phase 35 — Sample Gallery Expansion, Missing Feature Tutorials, & Docs/Screenshot Catch-Up](../plans/p035-gallery-tutorials-docs-catchup/000-overview.md) *(Completed — M132–M135)*

Closed every sample, tutorial, screenshot, and documentation gap accumulated across Phases 20–34 while fixing Sample Projects Gallery modal sizing stability. Expanded `SAMPLE_CATALOG` to 33 gallery cards (34 documented samples) and grew the illustrated tutorial library from `00`–`27` to `00`–`33` with six new feature guides. Refreshed outdated tutorials, website pages, screenshots, and progression metrics under automated parity checks.

## [Phase 36 — Website CLI Reference, Full-Parity CLI Agent Skill, & Standalone/Embedded MCP Servers](../plans/p036-cli-docs-skill-mcp/000-overview.md) *(Completed — M136–M140)*

Made ChipCutter's CAM engine and live desktop GUI session self-documenting and directly operable by both human machinists and AI agents with zero new external dependencies. Added an auto-generated `clap`-verified CLI Reference (Markdown + searchable web page), a full-parity `chipcutter-cli` Agent Skill, and the `chip-mcp` crate powering read-only-by-default standalone `chipcutter mcp` (`stdio` and Streamable HTTP). Shipped an opt-in embedded desktop GUI MCP server with live 3D viewport capture, atomic Undo, loopback-by-default security with mandatory network bearer tokens, and full 3-driver BDD coverage.

## [Phase 37 — Expanded Workholding Fixtures, Built-In Sample Persistence, & Desktop Workspace Polish](../plans/p037-workholding-and-workspace-polish/000-overview.md) *(Completed — M141–M145)*

Added parametric V-blocks, the Inception Machines Low Profile Vise, machinist parallels, and 1-2-3 setup blocks with full collision-solid verification across GUI, CLI, and MCP. Shipped portable `builtin://` sample model persistence, automatic isometric camera reset/fit on project load, compact embedded JPEG gallery thumbnails, and a persistent bottom status bar with Start/Stop MCP control. Closed the phase with 190 Active BDD scenarios (`0` `@ignore`, `0` `Not Yet Supported`) across all three drivers.

## [Phase 38 — Surface Cutting-Speed Heatmap, Live MCP Agent Indicator, & BDD Step Convergence](../plans/p038-finish-heatmap-mcp-bdd/000-overview.md) *(Completed — p38-m1–p38-m5)*

Shipped a physics-backed Surface Cutting-Speed and Finish-Estimate Heatmap across CPU and GPU simulation backends (zero WGSL shader changes), CLI (`--surface-finish`), MCP, and the 3D viewport with perceptual legends and rubbing/dwell/spike diagnostics. Extended the embedded MCP server and persistent bottom status bar with lock-isolated live session tracking (`McpSessionRegistry`) and a sanitized connected-agent indicator that never exposes bearer tokens. Converged fragmented single-use Gherkin steps onto canonical reusable vocabulary (`646` unique steps, `12.54%` reuse, `1.56×` ratio) and closed the phase with `198` Active BDD scenarios (`568/568` 3-driver parity, `0` `@ignore`, `0` `Not Yet Supported`).

## [Phase 39 — Parameterized BDD Step Templates & Reuse Convergence](../plans/p039-parameterized-bdd-templates/000-overview.md) *(Completed — p39-m1–p39-m5)*

Shipped a zero-dependency pure-Rust typed parameterized step template engine in `chip-bdd` (`{name:type}` for typed integer counts and closed-set `StepParam` domain enums plus optional plural `(s)` suffixes) that mechanically enforces Rule 1 by rejecting unconstrained `str`/`f64` wildcards while adding static ambiguity audits, `unused_enum_variants` checks, and `bdd-report --step-stats [--json]`. Added multi-agent MCP status bar connection scenarios (`behavior/gui/mcp_multi_agent_connections.feature`), upgraded `scripts/update_progression.py` and `docs/progression.html` with template-aware reuse parity (`--check-step-stats-parity`) plus BDD behavioral coverage and functional-area dashboard panels, and consolidated `23` zero-edit families plus `25` Rule 5 convergence families onto `59` parameterized templates (`58` cohesive `StepParam` enums matching `334` invocations). Lifted template-aware step reuse to `20.72%` (`110 / 531`, `1.94×` ratio across `1,031` invocations, `0` unused bindings, `0` unused variants) and closed with `201` Active BDD scenarios across `74` `.feature` files (`574/574` 3-driver parity, `0` `@ignore`, `0` `Not Yet Supported`).

## [Phase 40 — Composable Contextual BDD World, Kebab-Case Enums, & Step Builders](../plans/p040-contextual-bdd-builders/000-overview.md) *(Completed — p40-m1–p40-m5)*

Shipped a cursor-based composable `BddWorld` builder architecture (`WorldCursor`, `ModelFeatures`, `SetupTag`/`OpTag`, `OpContextParams`, `ContextSimPlan`, and multi-model `CliDriver` materialization via `world.model_files`), implicit project initialization on root contextual steps, and strict global lowercase ASCII `kebab-case` `StepParam` enforcement paired with the mechanical `no_ambiguous_adjacent_contextual_ops` audit. Validated contextual composition on a 2-file Pilot with an approved User Go/No-Go checkpoint before rolling it across `cam/`, `simulation/`, `setups/`, and `post/`, retiring six top-level `BddWorld` shadow state structs and replacing side-channel peeks in `setup_sim.rs` with `ContextSimPlan`, while migrating all `67` `StepParam` enums (`371` variants) onto uniform `kebab-case`. Slashed single-use `Given`s from `146` down to `34`, lifted template-aware step reuse to `27.29%` (`116 / 425`, `3.25×` ratio across `1,381` invocations, `68` templates matching `805` invocations, `0` unused bindings/variants, `0` non-`kebab-case` variants, `0` ambiguous adjacent ops), and closed with `202` Active BDD scenarios across `74` `.feature` files (`577/577` 3-driver parity, `0` `@ignore`, `0` `Not Yet Supported`).

## [Phase 41 — Pocket & 3D Clearing Behavioral Completeness & Inspector Parity](../plans/p041-pocket-clearing-bdd-parity/000-overview.md) *(Completed — p41-m1–p41-m5)*

Closed three UI-versus-kernel parity gaps across ChipCutter's pocketing and 3D cavity-clearing engines: analytical `FromPreviousTool` per-Z-slice Minkowski rest roughing in `Adaptive3D` (with aligned 3D `"Preceding"` rest tooltips and `chip-geom2d` courtyard-hole preservation in `union_simple_ccw_loops`), `even_stepdowns` honoring in `Waterline3D::build_base_z_levels` paired with dedicated inspector stepdown controls (`Maximum Stepdown` + conditional `Even Stepdowns` without a hiding `Multiple Depths` toggle), and region-validated `Pocket2D` finish-wall tangent leads/seam overlap gated in the `[Linking]` tab on `finish_wall_pass`. Promoted `20` new contextual `kebab-case` BDD scenarios across five new `.feature` files and five new `GenCtx`-driven procedural archetypes covering 3D open-channel breakout, indexed `3+1` holding-stub preservation, `Pocket2D`/`2D Adaptive`, `Adaptive3D`, `Waterline3D`, and headless inspector visibility parity with Rule 4 negative assertion tests. Closed with `222` Active BDD scenarios across `79` `.feature` files (`636/636` 3-driver parity across `CHIP_BDD_SEEDS=3`, `0` `@ignore`, `0` `@disabled`, `0` `Not Yet Supported`, `69` parameterized templates matching `934` of `1,561` invocations at `25.83%` / `3.45×` template-aware reuse, and exact Rust↔Python step-stats parity).

## [Phase 42 — Multi-Model & Multi-Body STEP Placement, Standalone G-Code Backplot, & Setup-Scoped Inspector Cleanup](../plans/p042-multimodel-backplot-and-inspector/000-overview.md) *(Completed — p42-m1–p42-m6)*

Delivered three cohesive CAM, verification, and desktop ergonomics capabilities across the full 21-crate workspace with zero new external dependencies: removed setup-scoped orientation/placement controls from the global Model Properties inspector (relocating legacy pose migration cleanly into Setup Inspector), shipped full multi-model projects and multi-body STEP assembly (`NAUO`/`ITEM_DEFINED_TRANSFORMATION`) per-Setup part placement (`SetupPartPlacement`, `CadDocument::compose`, signed winding-number Tri-Dexel target union, `SimDiagnostic.part_name`, interactive 3D Translate/Rotate gizmo, and full GUI/CLI/MCP parity), and introduced the pure-Rust Layer 4 `chip-gcode` crate powering standalone external G-code backplot & 6-rule crash verification (`chipcutter verify-gcode`, `verify_gcode` / `gui_open_gcode_backplot`, and isolated `WorkspaceMode::GCodeBackplot` with click-line-to-scrub `[G-Code Preview]`). Expanded the workspace to `21` crates, `26` CLI subcommands, and `49` core / `58` GUI MCP tools with synchronized CLI reference and Agent Skill parity, and promoted all `18` incoming scenarios across four new `.feature` files (zero Rule 5 edits to the `79` pre-existing `.feature` files) to close at `240` Active BDD scenarios across `83` `.feature` files (`687/687` 3-driver parity across `CHIP_BDD_SEEDS=3`, `0` `@ignore`, `0` `@disabled`, `0` `Not Yet Supported`, `69` parameterized templates matching `942` of `1,655` invocations at `23.08%` / `3.18×` template-aware reuse, and exact Rust↔Python step-stats parity).

## [Phase 43 — Behavior-Test-Only Line & Branch Coverage Reporting & Progression Integration](../plans/p043-bdd-line-branch-coverage/000-overview.md) *(Completed — p43-m1–p43-m4)*

Shipped deterministic, script-driven behavior-test-only line and branch code coverage (`[profile.bdd-coverage]` and `scripts/bdd_coverage.py`) running single-binary `bdd-report` (`cfg(test) = false`) across `in-process`, `cli`, and `gui` (`WGPU_BACKEND=vulkan`) with LLVM source-based instrumentation, `llvm-profdata merge -sparse` zero-double-counting deduplication, and mathematical set-union / unique-vs.-shared overlap proofs. Committed the live verified baseline in `docs/bdd-coverage.json` (`Core 18: 51.64%` lines / `40.05%` branches; `All 20: 49.88%` lines / `39.14%` branches; `in-process` `46.37%`/`36.53%`, `cli` `39.75%`/`33.02%`, `gui` `47.93%`/`37.42%` across `240` Active scenarios / `687/687` 3-driver parity) alongside `scripts/update_progression.py --check-coverage-ledger` and an interactive zero-dependency Canvas 2D coverage panel and 20-crate breakdown in `docs/progression.html`. Automated reproducible coverage runs and JSON/Markdown/HTML artifact uploads via the `bdd-coverage` job in `.github/workflows/ci.yml`, backed by `51` deterministic Python tests (`scripts/tests/`), zero new Rust crate dependencies, and zero `.feature` file modifications.

## [Phase 44 — 4th MCP BDD Backend, N-Backend Coverage Pipeline, & +20pp Behavioral Coverage Expansion](../plans/p044-mcp-bdd-driver-and-coverage/000-overview.md) *(Completed — p44-m1–p44-m7)*

Promoted ChipCutter's MCP server into a full fourth `chip-bdd` behavioral driver (`DriverKind::Mcp` in `crates/chip-bdd/src/driver/mcp/`) after closing 28 schema and structured-JSON response parity gaps across existing core MCP tools (zero new core tools), and generalized `scripts/bdd_coverage.py`, `docs/bdd-coverage.json` (`schema_version = 2`), `scripts/update_progression.py`, `docs/progression.html`, and `.github/workflows/ci.yml` to an N-backend coverage pipeline with verified weighted inclusion-exclusion deduplication and monotonic preservation of `v0.43.0` history. Promoted `+52` new contextual `kebab-case` BDD scenarios across `13` new `.feature` files (zero Rule 5 edits to the `83` pre-existing `.feature` files) to close at **`292` Active scenarios** across **`96` `.feature` files** (`1,063/1,063` 4-driver parity across `in-process` `292/292`, `cli` `244/244`, `gui` `288/288`, `mcp` `239/239`; `0` `@ignore`, `0` `@disabled`, `0` `Not Yet Supported`; `84` parameterized templates at `23.00%` / `3.27×` reuse across `2,007` invocations). Lifted live behavior-test-only LLVM coverage to **`Core 18: 73.09%` lines** (`+21.45 pp`, `133,432/182,552`) / **`53.35%` branches** (`+13.30 pp`, `20,541/38,504`), **`All 20: 74.15%` lines** (`+24.27 pp`, `142,443/192,100`) / **`53.62%` branches** (`+14.48 pp`, `21,265/39,662`), and **`chip-mcp: 75.27%` lines** (`+49.35 pp`) with zero new external Rust crate dependencies.

## [Phase 45 — Honest BDD Cleanup & 80%+ Line Coverage Across All 20 Workspace Crates](../plans/p045-honest-bdd-80-coverage/000-overview.md) *(Completed — p45-m1–p45-m8)*

Eliminated all **`27 / 27` audited stretched-step BDD anti-patterns** (`H1`–`H13`, `M1`–`M9`, `L1`–`L5`)—deleting `deep_coverage.rs`, removing unasserted coverage sweeps, fake `0`-frame GUI parity, Rule 7 direct state bypasses, and `world.driver` bypasses while permanently locking macro-enum, driver-routing, and `try_*` ceilings behind mechanical static guardrails (`crates/chip-bdd/tests/honesty_guards.rs`, `8/8` passing). Expanded the honest behavioral catalog to **`122` `.feature` files** (`+26` new files plus user-approved Rule 5 splits) and **`469` Active scenarios** (`1,512/1,512` 4-driver parity across `in-process 429/429`, `cli 331/331`, `gui 428/428`, `mcp 324/324` over `CHIP_BDD_SEEDS=3`; `0` `@ignore`, `0` `@disabled`, `0` `Not Yet Supported`; `124` templates at `198/1,025` = `19.32%` / `2.86×` reuse across `2,935` invocations). Proved live 4-backend LLVM `23.1.5` behavior-test-only coverage of **`>= 80.0%` across all `20 / 20` workspace crates** (`80.27%`–`97.59%`, including `chip-gui: 80.59%` [`+17.06 pp`] and `chip-cli: 81.58%` with `0%` `docgen`), lifting **`Core 18` to `82.54%` lines** (`+9.45 pp`, `151,412/183,442`) / **`62.59%` branches** (`+9.24 pp`, `24,162/38,602`) and **`All 20` to `83.13%` lines** (`+8.98 pp`, `160,424/192,990`) / **`62.59%` branches** (`+8.97 pp`, `24,887/39,760`) with `5/5` exact deduplication proofs (`0` double-counting) and zero new external Rust crate dependencies.

## [Phase 46 — Viewport Transform Gizmo, Multi-Model Placement, & 2D Drawing Group Scaling](../plans/p046-placement-gizmo-and-drawing-scaling/000-overview.md) *(Completed — p46-m1–p46-m5)*

Upgrades multi-model positioning and 3D viewport transform gizmo workflows (`chip-project` `LinearX`/`LinearY`/2D-grid arrangement, part-to-part alignment, Z grounding, CLI/MCP pose parity, all-plane `XZ`/`YZ`/`XY` always-on-top Pass 5B viewport gizmo handles with grazing-angle clamp, selectable pivot, live drag readout, two-row gizmo toolbar, and single-model `G`/`R`/`Esc` discoverability) alongside single-object 2D drawing group scaling and transforms (`SketchLayer::transform_entities` across all 7 `SketchEntity` variants including mixed `Circle` + `Polyline` DXF/SVG imports, uniform/fit-to-dimension scaling, import-modal and Sketch Inspector controls, and CLI/MCP parity). Promoted all `17` scenarios across `4` new `.feature` files (with zero edits to the `122` pre-existing `.feature` files) to **`486` Active scenarios** across **`126` `.feature` files** (`1,559/1,559` 4-driver parity across `in-process 439/439`, `cli 341/341`, `gui 445/445`, `mcp 334/334` under `CHIP_BDD_SEEDS=3`; `0` `@ignore`, `0` `@disabled`, `0` `Not Yet Supported`; `8/8` `honesty_guards.rs` passing) with zero external crate dependencies.

## [Phase 47 — 2D Sheet Nesting & Patterned Instancing, Tabbed Multi-Project Workspace, & Zero-Warning Built-In Samples](../plans/p047-nesting-instancing-tabs-samples/000-overview.md) *(Planned — p47-m1–p47-m6)*

Adds parametric patterned model instancing (2D rectangular arrays, polar arrays, and mirrored instances with right-handed B-Rep/mesh winding reflection in `CadDocument::compose`) and pure-Rust true-shape 2D sheet nesting (tool-diameter spacing, grain-direction rotation rules, overflow reporting, optional stock sync, and shared holding tabs bridging adjacent nested parts/instances across GUI, CLI, and MCP). Introduces a multi-project tabbed desktop workspace with an embedded zero-tab main-window Welcome view (eliminating the floating Welcome dialog modal so bare startup and closing the final tab show Welcome content directly in the main window while opening any item creates the first tab, backed by `ProjectTab` isolation, background-job/MCP tab safety, GPU scene-cache invalidation, duplicate-path focus, and individual + Close All Tabs unsaved-changes guards) and resolves all built-in sample GUI warnings (including V-Carve/SVG hardwood material preset mismatches and helical-bore advisor alerts) with an automated 50-sample zero-warning regression gate. Adds `19` incoming `@ignore` scenarios across `5` new `.feature` files with zero new external crate dependencies.
