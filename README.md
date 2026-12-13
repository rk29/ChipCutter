# ChipCutter

**ChipCutter** is an offline desktop 2.5D, 3-Axis Surface, V-Carve, & 4th-Axis Rotary Computer-Aided Manufacturing (CAM) application (`chip-gui`) and headless CLI (`chipcutter`).

It turns 3D **STEP** B-Rep CAD solids (`AP203` / `AP214` / `AP242`), 3D triangle meshes (**STL**, **OBJ**, **3MF**), 2D **DXF / SVG** vector drawings, and parametric 2D sketches & typography into physically verified, arc-accurate (`G2`/`G3`) and inverse-time 4-axis (`G93`) CNC milling, routing, engraving, surfacing, and rotary G-code—without external CAD build dependencies, cloud accounts, or copyleft libraries.

![ChipCutter Desktop CAM Interface — Simultaneous 4-Axis Helical Flute](docs/images/chipcutter-gui.png)

> **Project Website & Illustrated Docs:** [**https://rk29.github.io/ChipCutter/**](https://rk29.github.io/ChipCutter/) · [**Sample Projects Gallery (34 Samples)**](docs/samples/README.md) · [**Tutorials (00–33)**](docs/tutorials/README.md) · [**CLI Reference**](docs/cli-reference.md) ([Searchable Web Edition](https://rk29.github.io/ChipCutter/cli-reference.html)) · [**AI Agents & MCP Guide**](docs/mcp-and-agents.md)

---

## Download & Install (Prebuilt Releases)

Ready-to-run desktop & CLI packages for Linux, Windows, and macOS are published on the [**GitHub Releases**](https://github.com/rk29/ChipCutter/releases) page alongside a unified `SHA256SUMS.txt` checksum manifest.

### Linux (Flatpak & Standalone CLI)

Install the sandboxed desktop + CLI Flatpak bundle (`x86_64`):

```bash
# Install for the current user (requires Flathub / Freedesktop runtime):
flatpak install --user ChipCutter-<version>-linux-x86_64.flatpak

# Launch the desktop CAM application:
flatpak run io.github.rk29.ChipCutter

# Run the bundled headless CLI:
flatpak run --command=chipcutter io.github.rk29.ChipCutter --version
flatpak run --command=chipcutter io.github.rk29.ChipCutter list-posts
```

For headless servers, CI pipelines, or non-Flatpak workflows, download the standalone CLI archive `chipcutter-<version>-linux-x86_64.tar.gz`, extract it, and place `chipcutter` on your `PATH`.

### Windows (`x86_64`)

- **Installer (recommended):** Download and run `ChipCutter-<version>-windows-x86_64.msi`. This installs `chip-gui.exe` and `chipcutter.exe`, adds Start Menu shortcuts, registers `.chip.toml` / `.chipz` file associations, and optionally adds `chipcutter.exe` to your `PATH`.
- **Portable archive:** Download and extract `ChipCutter-<version>-windows-x86_64.zip` anywhere and launch `chip-gui.exe` (or run `chipcutter.exe` from PowerShell / Command Prompt).

> **Windows SmartScreen note:** Unsigned community releases may trigger a *"Windows protected your PC"* prompt on first launch. Verify the download against `SHA256SUMS.txt` below, then click **More info** → **Run anyway**.

### macOS (Universal2 — Apple Silicon & Intel)

- **Desktop App (`.dmg`):** Download `ChipCutter-<version>-macos-universal.dmg` (macOS `12.0+`, native `arm64` + `x86_64`), open the disk image, and drag **`ChipCutter.app`** into **`Applications`**.
- **Optional CLI symlink:** Expose the bundled `chipcutter` CLI in your terminal:
  ```bash
  ln -s /Applications/ChipCutter.app/Contents/MacOS/chipcutter /usr/local/bin/chipcutter
  chipcutter --version
  ```
  A standalone Universal2 CLI archive (`chipcutter-<version>-macos-universal.tar.gz`) is also attached to each release for terminal-only setups.

> **macOS Gatekeeper note:** Community releases that are ad-hoc signed (not Apple-notarized) may show a Gatekeeper warning on first launch. After verifying `SHA256SUMS.txt`, either **right-click `ChipCutter.app` → Open** in Finder or clear the download quarantine attribute:
> ```bash
> xattr -dr com.apple.quarantine /Applications/ChipCutter.app
> ```

### Verifying Checksums

Download `SHA256SUMS.txt` from the same GitHub Release alongside your installer/archive and verify its SHA-256 digest before running:

```bash
# Linux (ignores artifacts you did not download):
sha256sum -c --ignore-missing SHA256SUMS.txt

# macOS (check a specific downloaded file against SHA256SUMS.txt):
grep "ChipCutter-<version>-macos-universal.dmg" SHA256SUMS.txt | shasum -a 256 -c -
```

```powershell
# Windows (PowerShell):
Get-FileHash .\ChipCutter-<version>-windows-x86_64.msi -Algorithm SHA256
# Compare the Hash output with the matching line in SHA256SUMS.txt
```

---

## Highlights

- **STEP B-Rep Kernel, Multi-Body STEP Assemblies, & Associative Reload (`Ctrl+R`):**
  - Imports ISO 10303-21 `.step`/`.stp` solids and multi-body assemblies (`NAUO` + `ITEM_DEFINED_TRANSFORMATION` rigid placements + shared-shell instancing) via `monstertruck`, automatically normalizing units (`mm` / `in`) into a canonical `f64` millimeter kernel and classifying analytic planar faces, cylindrical holes/bosses, cones, lines, and circular arcs.
  - Supports **multi-model projects** (combining multiple STEP/STL/OBJ/3MF parts on shared Setup stock) and **multi-body STEP assemblies** where each solid body is independently selectable, include/excludable, and transformable per Setup (`SetupPartPlacement`, interactive 3D Translate/Rotate viewport gizmo, and union stock auto-sizing) while preserving initial assembly relative positions.
  - Interactive 3D BVH ray-picking of planar faces, closed edge loops, shortest-path open edge chains, coplanar faces, and same-diameter holes with automatic Z-top / Z-bottom inference and part-local selection bindings (`SelectionBinding.model_id`).
  - **Associative CAD Revision Re-Matching:** Reloading an edited STEP model (`Ctrl+R` or `chipcutter reload-step --model <id>`) re-binds Setup WCS references first, fuzzy-matches modified/shifted features via `GeometricSignature` scoped to that model, heals open edge chains, marks matched operations `Dirty`, and flags deleted or ambiguous features for 1-click recovery while preserving all tool, feed/speed, height, pass, and holding-tab settings.

- **Multi-Setup WCS, Per-Setup Model & Stock Orientation/Placement, & Parametric Machinist Expressions:**
  - Non-destructive per-Setup rigid model pose (**`Setup.model_transform`** via **`Model Orientation & Placement (This Setup)`**: arbitrary axis/angle, `Y-Up -> Z-Up`, `±90° X/Y/Z`, 3D viewport **`Lay Flat on Face…`**, **`Align Edge -> +X / +Y…`**, `Rx/Ry/Rz`, `Center XY`, `Drop Bottom to Z=0`, `Move X/Y/Z`, plus 1-click **`Migrate Pose to Active Setup`** for legacy projects) paired with project-level **`ModelTransform`** uniform/non-uniform **Scale** & **`Target Size X/Y/Z`** (preserved across `Ctrl+R` reload and `.chipz` bundles, plus `chipcutter setup set-model-pose` & `chipcutter transform-model`).
  - Independent per-Setup **`Stock Orientation & Placement`** (**`Setup.stock_transform`**) with per-axis `Fixed-Size Box Stock` alignment, rotated **OBB 27-point** stock WCS datums, automatic volumetric **Tri-Dexel** promotion for tilted stock, and `chipcutter setup set-stock --rot-*`.
  - Multiple Setups (`G54`–`G59.3`) per project with box or cylindrical stock, B-Rep face/edge WCS orientation alignment (including tilted parts, Op-2 `Flip +Z`, `Clock X 90°`, and arbitrary `Fine Z Rot (°)`), and an interactive 3D **27-point** stock/model WCS origin picker.
  - Every dimensional input accepts mixed-unit formulas and variables (`1/4 in`, `tool_d * 0.4`, `model_top_z + 10 mm`, `hole_d / 2`).

- **Pure-2D DXF / SVG Vector Import, Parametric Sketches, & Dual-Mode CAM Typography (`chip-sketch`):**
  - **Zero-STEP Pure-2D CNC Jobs & Associative 3D Face Sketches:** Import AutoCAD **DXF** (`LINE`, `ARC`, `CIRCLE`, `LWPOLYLINE` with true bulge arcs, `SPLINE`, `INSERT` blocks) and W3C **SVG** (`path` Béziers/arcs, shapes, `viewBox`, CSS/physical units) with endpoint gap healing (`0.05 mm`) and even-odd island nesting, or author parametric **Rectangles** (with fillets), **Circles**, **Slots**, **Regular Polygons**, **Bolt Circles / Linear Grids**, and **Polylines** directly on Setup XY or any planar 3D STEP face.
  - **Dual-Mode CAM Typography:** TrueType / OpenType (`.ttf`/`.otf`) closed-outline text (`skrifa` + bundled `DejaVuSans-Bold` + custom fonts packed inside `.chipz` `fonts/*`) for pocketing and V-carving, plus built-in **Hershey** single-line stroke fonts (`SimplexSans`, `EngineeringRoman`) for fast 1-pass part-number engraving.

- **2.5D, 3-Axis Surface, V-Carve, & 4th-Axis Rotary Machining Strategies:**
  1. **Facing** — Zig-zag or one-way surfacing configured via the unified **`[Geometry]` → `Cutting Area / Machining Boundary`** card (`Stock Bounds`, true projected `Model Silhouette`, or exact-polygon `Selected Regions` with raised-island preservation, `Tool Containment`, and signed `Boundary Offset`), pass extension, and corner roll arcs.
  2. **2D Contour / Profile** — Exact circular-arc offsetting (`cavalier_contours`), multi-depth stepdowns, helical/linear ramps, horizontal + vertical tangent lead-in/out arcs, rough/finish wall passes, optional `Clip to Stock Bounds` & `Open Chain Extension`, 2.5D Rest Machining, and automatic or click-on-contour rectangular/triangular holding tabs.
  3. **2D Pocket & High-Speed 2D Adaptive Clearing** — Closed pockets with arbitrary islands, open-shoulder air-entry pockets, and **`Clear Outside Selected Bosses to Stock`** boss-clearing mode (`Pocket Area Mode` + `Open Outer Boundary`) using either contour-parallel/zig-zag clearing OR constant-engagement **2D Adaptive / Trochoidal Clearing** (`optimal_load` `ae`, `both_ways` dynamic Climb/Conventional feed, micro-lift smooth arcs, radial chip-thinning feed boost) plus exact **2.5D Rest Machining** (`FromPreviousTool` & multi-operation `FromPrecedingOperations` DAG waves).
  4. **Drilling, Helical Bore Milling, & Helical Thread Milling** — Spot, simple drill (`G81`), peck drill (`G83`/`G73`), multi-pitch helical interpolation + flat-bottom cleanup circle for oversized bores, plus single-point & multi-form **Helical Thread Milling** with built-in **ISO Metric Coarse/Fine** and **Unified UNC/UNF** thread tables, internal/external climb/conventional kinematics, equal-area radial passes, spring passes, pitch-diameter gauge offset, and centerline arc feedrate compensation.
  5. **Edge Chamfering & 2D Curve Trace** — Exact chamfer-mill tip-offset kinematics (`tip_dia`, included angle, `tip_offset`) for both sharp unmodeled CAD edges and modeled `45°` bevel faces, plus 1-pass centerline curve/Hershey engraving.
  6. **3D Medial-Axis V-Carving, Two-Tool Flat Clearance, & Mated V-Inlays** — Simultaneous 3-axis `(X, Y, Z)` Voronoi medial-axis V-carving (`boostvoronoi`) with razor-sharp 3D corner climbs, optional `flat_depth` clamping with **Two-Stage Flat Endmill Area Clearance**, and mirrored **Male V-Inlay Plug** generation (`start_depth` engagement + `glue_gap_bottom`).
  7. **3-Axis Surface Milling over `STL` / `OBJ` / `3MF` Meshes & STEP Solids** — Pure-Rust `MeshBvh` exact `f64` Drop-Cutter & Push-Cutter kernel powering **3D Adaptive Roughing**, **3D Waterline / Z-Level**, **3D Parallel Raster Finishing**, **3D Constant-Scallop Finishing** (Sethian Fast-Marching Eikonal), and **3D Pencil Cleanup** (morphological ball-in-ball Minkowski rest residual)—all governed by the unified **`[Geometry]` → `Cutting Area / Machining Boundary`** card with true projected 2D **`Model Silhouette`** and live 3D viewport boundary previews.
  8. **4th-Axis Rotary Milling (`A` / `B` / `C`) & Rotary Module Fixtures** — Configurable rotary setups with 1-click **`Center WCS on Rotary Axis`**, built-in **`FixtureKind::RotaryModule`** 3D collision fixtures (`CarveraAir4thAxis` / `MakeraZ14thAxis`, selectable **4-jaw Sanou K02-50** or **3-jaw** chucks, **`Stock Grip Depth`** auto-opening jaws, optional **Tailstock**, bidirectional `[4th Axis]` ↔ `[Fixtures]` sync), and polar `CylindricalStock` verification with **part-window metrology** supporting **2-Linear + Rotary Cylindrical Wrapping (`Z+X+A` / `Z+Y+B`)**, **Continuous Rotary Spiral & Axial Surfacing**, **Indexed `3+1` Multi-Face Milling** (with B-Rep face-normal alignment), and **Simultaneous 4-Axis (`X+Y+Z+A/B`)** off-centerline auto-tilted helical milling—hardened with **circumscribed box-stock `StockTop` corner roughing**, **off-axis centerline void lateral probing**, `G93` inverse-time feedrates (`carvera_4axis`, `linuxcnc_4axis`, `grblhal_4axis`, and swapped-axis `grbl_rotary_wrap`), and **`[Geometry]` → `4th-Axis Rotary Cutting Area (-U / +U)`** live 3D cylindrical sector + chuck keep-out previews.
  9. **3D Edge Deburring & Undercut Milling (`Deburr3D`, `SlotUndercut`, `Dovetail`, `Undercut3D`)** — Relieved-neck `SlotMill`, `DovetailCutter`, and `LollipopEndmill` cutters powering non-planar 3D edge deburring with automatic `FlatBvh` inside-corner wall collision trimming and Lollipop underside back-chamfering, DIN 650 / ASME T-Slots & blind entry-bore keyways, internal & external `60°` dovetails, and Lollipop 3D overhang finishing—with `[Geometry]` XY cutting-area clipping and CPU & GPU Tri-Dexel verification.
  10. **Engagement-Aware Feedrate Optimization & 3D Workholding / Modular Fixture Plates** — Curvature- and engagement-aware feed modulation (sharp-corner lookahead deceleration, internal-arc perimeter-to-centerline scaling, radial chip-thinning boost) with timeline telemetry, plus 3D fixtures (`ViseJaws`, `ToeClamp`, `Spoilboard`, **`RotaryModule`**, SMW metric/imperial **`FixturePlate`**—with `SMW Metric 20mm` defaulting to **`Staggered Combined`** and **opposite-end/opposite-side balanced 2-clamp placement** `u_0 · u_1 < -0.5`—keep-outs, imported fixtures), **Probed Dowel-Pin WCS** (`Stock Top` / `Plate Top` + `DX / DY` reference-pin offset callouts & opt-in GRBL/LinuxCNC probe macros), **Auto-Avoid Rapids**, Rule 6 `FixtureCollision`, multi-setup `G54 → G55` Tri-Dexel stock carryover, **Flip-Jig Dowel-Pin Wizard**, **Vise-to-Fixture-Plate Dowel Flip Wizard**, and **Auto Soft-Jaw Generator**.

- **Machine Definitions & Unified Global Tool Library (`machines/`):**
  - Ships with 7 read-only built-in profiles: **`Generic 3/4-Axis CNC Mill`**, **`Millennium Machines Milo v1.5 (LDO Kit)`**, **`Millennium Machines Milo v2.0`**, **`Voron Cascade`**, **`Makera Carvera`** (6-tool ATC + 4th-axis rotary), **`Makera Carvera Air`**, and **`Makera Z1`** (canonical ID `carvera-z1` with friendly alias `makera-z1`)—each designating its preferred starter cutter set alongside travel envelope, spindle RPM limits, simulation kinematics, default post-processor, and rotary capacity, with non-blocking envelope/RPM/feedrate diagnostics in GUI & CLI.
  - **Unified Global Tool Library (`default.tools.toml`):** Every built-in catalog cutter and user custom cutter stays accessible across all machines (`All Tools` | `Preferred (<Active Machine>)` | `My Custom Tools`), with live search filtering across **Tool Library**, **Machine Manager** (`Filter machines…`), and **Post Profile Inspector** (`Filter post profiles…`).
  - Built-in profiles remain read-only so application upgrades stay clean; clone any machine into upgrade-safe user configuration space (`~/.config/chipcutter/machines/*.machine.toml`), clone built-in cutters into **`My Custom Tools`** (`~/.config/chipcutter/default.tools.toml`), or export/share and import single-file `.machine.toml` bundles via the **Machine Manager** (`Setup → Machine Manager…`) or `chipcutter machines`.

- **Project-Level Workpiece Material (`13` Built-In Materials), `Auto (Derived)` Presets, Machinability Advisor, Click-to-Measure (`M`), & Reach Heatmap:**
  - Set the project's **Workpiece Material** once in **Project Inspector / Project Properties** (**`13` curated built-in materials**—including **Aluminum 6063-T5 Extrusion**, **Epoxy / Tooling Board**, and **Machinable Wax**—plus custom $K_c / u_s / h_{\min}$ constants) with canonical **`material_id`** preset matching, dynamic **`Auto (Derived from <Material>)`** (`__auto_material__`) physics-derived presets for any material, **`PresetMatchQuality`** badges (**`Matches`** / **`Family`** / **`Mismatch`**), and 1-click **`+ Save Preset`**.
  - Real-time **`Machinability & Safety`** card in Operation Inspector **`[Tool]`** and Setup-wide summary table in **`Diagnostics & Log`** reporting **MRR**, torque-derated **Spindle Load (%)**, **Radial Force**, stepped-cantilever **Tip Deflection (`um`)**, **Bending Safety Factor** (flute-count-aware core stiffness), effective **`h_max`**, **Stickout `L/D`**, and **Preset-Material Mismatch** warnings—with atomic-Undo 1-click **`Apply Safe Fix`** actions, helical bore **`Inner-Arc Feed Comp`** & **`Chip-Clear Retract`**, and headless CLI gating (`chipcutter validate --physics / --strict-physics --json`).
  - Exact-`f64` Setup-WCS in-viewport **`Measure` (`M`)** tool (`3D Distance`, `dX/dY/dZ`, hole diameter/pitch/depth, `Copy`, `Set Op Bottom Z`) and background-cached **`Reach / Min-R`** 3D heatmap highlighting tight concave corners (amber) and flute/stickout reach violations (amber/crimson).

- **Streamlined Tool Management, Machine-Switch Swapping, & Coupled SFM / Chipload Calculator:**
  - Supports Flat, Ball, Bull-Nose, Chamfer, Face Mill, Twist Drill, single-point / multi-form **Thread Mill**, `SlotMill`, `DovetailCutter`, and `LollipopEndmill` geometries with canonical `material_id` presets across all `13` built-in materials, `Auto (Derived)` virtual presets, radial chip-thinning compensation, `.tools.toml` libraries, and a **Fusion 360 `.json` / `.tools` (ZIP)** importer.
  - Workspace chrome features a single top-toolbar **`Tools`** button, an actionable CAM Browser **`Project Tools`** card (`+ Add Tool…`, `N ops` / `Unused` badges, guarded removal, and 1-click `Remove Unused`), **`Project Tools` / `Preferred for <Machine>` / `All Tools`** grouped **`Active Cutter`** search, and a guided **Switch Machine — Select Replacement Tools** dialog applying tool swaps + optional pruning in a single atomic Undo step.

- **GPU-Accelerated Heightmap, Cylindrical, & Tri-Dexel 3D Volumetric Simulation, Smooth Mesh Skinning, Error-Volume Metrology, & Mandatory 6-Rule Crash Gate:**
  - Multi-threaded `rayon` toolpath generation (`Ctrl+G`), `< 1 ms` `100`-step Undo/Redo (`Ctrl+Z` / `Ctrl+Y`), wall-clock execution timing logged in the **Activity Log** for every generation and simulation run, and an optional **`wgpu` Compute** simulation backend (`Auto (GPU)` / `GPU` / `CPU`) with zero-readback GPU stock rendering and `< 0.1 ms` interactive **Error Heatmap** updates.
  - Switch between fast **2.5D Z-Dexel Heightmap** (plus polar cylindrical 4th-axis stock) and full **3D Tri-Dexel Volumetric** simulation—with crease-preserving **CPU & GPU Simulation Mesh Skinning** (3D Surface Nets centroids & C1 corner normals) configured in **`Settings → Simulation`** (`Ctrl+,` or the Simulation Timeline status chip)—alongside interactive 3D machined-stock & revolved cutter/shank/holder playback and trapezoidal-acceleration cycle-time estimation.
  - **Quantitative Stock-vs-Target Error Metrics & Deviation Heatmap:** Computes Total / Excess / Gouge Error Volume (`mm³` & `%`), Removal Efficiency, **RMS**, MAE, Mean Signed Bias, P95/P99, In-Tolerance Surface %, Max Excess/Gouge with 1-click camera **`Locate`**, Per-Operation Error Progression, diverging Red/Green/Blue 3D Error Heatmap, and structured JSON reports via `chipcutter simulate --engine tri-dexel --backend gpu --benchmark --report`.
  - **6-Rule Physical Verifier & Multi-Body Gouge Attribution:** Automatically checks every setup for `G0` rapid-into-stock crashes, target B-Rep/mesh part gouges (`> 0.02 mm`, including signed winding-number multi-body Tri-Dexel union targets with `part_name` gouge attribution), non-cutting shank/flute-length/neck collisions, holder collisions, non-center-cutting plunges, and 3D workholding **`FixtureCollision`**—blocking unsafe G-code export in both CLI and GUI.
  - **Standalone External G-Code Backplot & 6-Rule Crash Verifier (`chip-gcode` + `chipcutter verify-gcode`):** Open any external `.nc`/`.ngc`/`.tap`/`.gcode`/`.cnc` program (RS274NGC, GRBL, grblHAL, LinuxCNC, Fanuc, Haas) in the isolated desktop **G-Code Backplot** workspace mode (live click-line-to-scrub `[G-Code Preview]` + line-linked `[Diagnostics]`), via `chipcutter verify-gcode`, or via MCP (`verify_gcode` / `gui_open_gcode_backplot`) to run volumetric Tri-Dexel material removal and all 6 crash rules with 1-based G-code line provenance and optional reference-CAD metrology.

- **Configurable TOML Post-Processors & Portable `.chipz` Bundles:**
  - Ships with built-in **Grbl 1.1 / FluidNC** (automatic file-per-tool splitting—including Two-Stage Flat Endmill + V-Bit V-Carve operations—`<= 80`-char line guard, quadrant arc splitting, expanded peck drills), **grblHAL / FluidNC ATC**, **Makera Carvera (`carvera` / `carvera_4axis`)** (`M6`, `G28`/`M2` postamble, no `G53 G0 Z0` retract), and **LinuxCNC (RS274NGC)** (`M6` + `G43 H`, `G64 P`, native canned cycles) profiles in [`posts/`](posts/).
  - Git-diff-friendly `.chip.toml` project manifests (`schema_version = 3`, backward-compatible with `v1` and `v2`) plus byte-deterministic, self-contained **`.chipz`** portable bundles (`project.chip.toml` + `models/*.step` + `vectors/*.{dxf,svg}` + `fonts/*.{ttf,otf}` + custom `posts/*.post.toml` + custom `machines/*.machine.toml`).

- **Studio Dark / Daylight Light Desktop UX, Active Setup Workflow, & Unified Settings (`Ctrl+,`):**
  - Centralized `ThemeTokens` design system with WCAG-verified **Studio Dark** and **Daylight High-Contrast Light** themes (including theme-coupled 3D `wgpu` studio background & WCS grid), zero-dependency procedural HiDPI vector iconography, aligned two-column Inspector property grids, live 3D `[Geometry]` cutting-area boundary previews, and `fx` scoped-variable expression autocomplete & nudging.
  - **Active Setup Workflow & Unified Settings Page:** Clearly highlighted **Active Setup** cards in the CAM Browser paired with top action bar operation creation (`+ Sketch`, `+ Adaptive`, `+ Contour`, `+ V-Carve`, categorized `+ Op ▾`), dedicated **Settings Page** (`Edit → Settings…` / `Ctrl+,` or top-right `Settings` button: General & Appearance, Viewport & Navigation, Simulation, Machine Defaults), **Quick-Start Welcome Overlay & Sample Projects Gallery**, fuzzy **`Ctrl+K` Command Palette**, **`F1` / `?` Keyboard Shortcut Cheat-Sheet**, active 3D/2D viewport pick guidance HUD, drag-and-drop operation reordering, and cross-session **`~/.config/chipcutter/prefs.toml`** persistence.

---

## Quickstart

### 1. Prerequisites
- **Rust `1.85+` stable** (Rust Edition 2024).
- On Linux, install native windowing/Vulkan headers for `chip-gui` (macOS and Windows include Metal / DirectX 12 windowing out of the box—see [**`DEVELOPMENT.md`**](DEVELOPMENT.md) for Ubuntu/Debian, Fedora, Arch, macOS, and Windows setup commands).

### 2. Launch the Desktop CAM Application (`chip-gui`)
```bash
# Launch the desktop CAM workspace (opens the Quick-Start Welcome Overlay on bare launch):
cargo run --release -p chip-gui

# Launch directly into built-in 3D STEP, Workholding, Undercut/Deburr, Thread Mill, Mesh, 4th-Axis Rotary, Pure-2D, or V-Carve samples:
cargo run --release -p chip-gui -- --sample cam-torture
cargo run --release -p chip-gui -- --sample two-sided-vise
cargo run --release -p chip-gui -- --sample fixture-plate-dowel-flip
cargo run --release -p chip-gui -- --sample undercut-deburr
cargo run --release -p chip-gui -- --sample feed-opt-pocket
cargo run --release -p chip-gui -- --sample thread-mill
cargo run --release -p chip-gui -- --sample mesh-dome
cargo run --release -p chip-gui -- --sample rotary-4axis
cargo run --release -p chip-gui -- --sample pure-2d
cargo run --release -p chip-gui -- --sample vcarve

# Launch in Daylight Light shop-floor theme (theme choice persists in prefs.toml):
cargo run --release -p chip-gui -- --theme light

# Or open an existing .chip.toml project, .chipz bundle, .dxf/.svg vector, or .step model directly:
cargo run --release -p chip-gui -- path/to/part.step
```

#### Essential Desktop Shortcuts
| Shortcut | Action |
|---|---|
| `Ctrl+K` | Open fuzzy **Command Palette** across all actions, views, & sample jobs |
| `Ctrl+,` | Open unified **Settings** page (Appearance, Viewport, Simulation, Machine Defaults) |
| `F1` / `?` | Open **Keyboard Shortcut & Mouse Reference** cheat-sheet |
| `Ctrl+G` | Generate dirty 2.5D / 3D V-Carve toolpaths on background `rayon` pool |
| `Ctrl+D` / `Del` | Duplicate focused operation / Delete focused operation or sketch entity |
| `Ctrl+Up` / `Ctrl+Down` | Reorder focused operation within its Setup (or drag-and-drop row) |
| `Ctrl+R` | Reload active STEP model & associatively re-match CAM features |
| `Ctrl+O` / `Ctrl+S` | Open (`.chip.toml` / `.chipz`) / Save (`.chip.toml`) project |
| `Ctrl+Z` / `Ctrl+Y` | Instant Undo / Redo (`100` steps) |
| `Space` | Play / Pause 3D simulation timeline scrubbing |
| `P` / `F` | Toggle Orthographic vs. Perspective camera / Fit model to viewport |
| `Esc` | Exit active 3D picking / sketch mode or cancel in-flight generation |

### 3. Headless CLI Workflow (`chipcutter`)
Every non-visual CAD, scriptable project/setup/sketch/operation/keep-out/workholding authoring, measurement, reach, cutting-physics advisor, toolpath generation, simulation, post-processing, associative reload, profile management, and bundling feature works headlessly without a GPU or display server (with `--json` machine-readable output and `--config-dir` / `CHIPCUTTER_CONFIG_DIR` isolation). See the complete auto-generated [**CLI Reference (`docs/cli-reference.md`)**](docs/cli-reference.md) or the [**interactive searchable web edition**](https://rk29.github.io/ChipCutter/cli-reference.html) for every command, flag, default, value enum, exit code, and JSON contract:

```bash
# 1. Script a new Pure-2D or 3D project from scratch (project / setup / sketch / op / keepout / workholding)
cargo run -p chip-cli -- project new /tmp/plate.chip.toml --name "Sensor Plate" --machine milo-1.5 --material aluminum-6061-t6 --pure-2d
cargo run -p chip-cli -- setup set-stock /tmp/plate.chip.toml --mode fixed-box --x 100 --y 60 --z 12 --rot-z 15
cargo run -p chip-cli -- setup set-model-pose /tmp/plate.chip.toml --setup setup_1 --rot-z 15 --center-xy --drop-z0 --json
cargo run -p chip-cli -- sketch create /tmp/plate.chip.toml --setup setup_1 --id sk_panel --name "Plate Outline"
cargo run -p chip-cli -- sketch add-rect /tmp/plate.chip.toml --sketch sk_panel --width 80 --height 40 --corner-radius 4
cargo run -p chip-cli -- op add /tmp/plate.chip.toml --strategy contour-2d --name "Outer Profile" --tool T1
cargo run -p chip-cli -- keepout add /tmp/plate.chip.toml --name "Clamp Zone" --box 40,0,5,20,20,10 --radial-clearance 2.0
cargo run -p chip-cli -- workholding add-vise /tmp/plate.chip.toml --jaw-width 100 --jaw-height 30
cargo run -p chip-cli -- workholding add-rotary /tmp/plate.chip.toml --preset carvera-air --chuck 4-jaw --json
cargo run -p chip-cli -- workholding add-plate /tmp/plate.chip.toml --preset smw-20mm --json
cargo run -p chip-cli -- workholding add-pin /tmp/plate.chip.toml --fixture plate_1 --grid -3,0 --reference-datum --json
cargo run -p chip-cli -- workholding add-plate-clamp /tmp/plate.chip.toml --fixture plate_1 --grid -4,-2 --yaw 180 --json
cargo run -p chip-cli -- setup set-wcs /tmp/plate.chip.toml --origin fixture-pin --fixture plate_1 --pin pin_1 --z-datum plate-top --emit-probe-macro true --json
cargo run -p chip-cli -- workholding plate-flip-wizard /tmp/torture.chip.toml --preset smw-20mm --flip-axis x --pin-count 2 --clamp-count 2 --probed-pin-wcs true --json

# 2. Generate a sample machined STEP solid + seeded 8-operation .chip.toml project, then inspect & measure
cargo run -p chip-cli -- generate-sample-step /tmp/torture.step --cam-torture --project-out /tmp/torture.chip.toml
cargo run -p chip-cli -- inspect /tmp/torture.step --json
cargo run -p chip-cli -- measure /tmp/torture.step --entities --json

# 3. Check cutter reach / min internal radius & cutting-physics machinability advisor (and apply safe fixes)
cargo run -p chip-cli -- reach /tmp/torture.chip.toml --tool T1 --json
cargo run -p chip-cli -- advisor check /tmp/torture.chip.toml --json
cargo run -p chip-cli -- advisor fix /tmp/torture.chip.toml --all -o /tmp/torture_safe.chip.toml

# 4. Generate toolpaths (with optional structured CL-data JSON) & validate project/physics invariants
cargo run -p chip-cli -- generate /tmp/torture.chip.toml --emit-cl /tmp/torture_cl.json --json
cargo run -p chip-cli -- validate --generate --physics /tmp/torture.chip.toml

# 5. Run headless stock removal (heightmap or tri-dexel) & 6-rule crash/gouge + error-volume/RMS report
cargo run -p chip-cli -- simulate /tmp/torture.chip.toml --engine tri-dexel --resolution fine --tolerance 0.05 --report /tmp/sim_report.json

# 5b. Backplot & 6-rule crash-verify any standalone external G-code file (.nc / .ngc)
cargo run -p chip-cli -- verify-gcode /tmp/external_job.nc --stock-box 100,80,20 --tool T1:flat:6.0 --json

# 6. Build safety-verified G-code (LinuxCNC single ATC file or Grbl split-by-tool files)
cargo run -p chip-cli -- build /tmp/torture.chip.toml -o /tmp/out_linuxcnc --post linuxcnc
cargo run -p chip-cli -- build /tmp/torture.chip.toml -o /tmp/out_grbl --post grbl

# 7. Pack a self-contained portable .chipz archive & associatively reload a revised STEP model
cargo run -p chip-cli -- bundle pack /tmp/torture.chip.toml -o /tmp/torture.chipz
cargo run -p chip-cli -- reload-step /tmp/torture.chip.toml --step /tmp/torture_v2.step -o /tmp/torture_v2.chip.toml

# 8. Manage tool libraries, coupled feeds/speeds calculator, machines, & post-processor profiles
cargo run -p chip-cli -- tools list --project /tmp/torture.chip.toml --json
cargo run -p chip-cli -- tools calc --diameter 6.0 --flutes 3 --vc 200 --fz 0.04 --ae 0.6 --json
cargo run -p chip-cli -- tools import-fusion shop_tools.json -o shop.tools.toml
cargo run -p chip-cli -- machines list
cargo run -p chip-cli -- machines clone carvera-air my-carvera --name "My Carvera Air"
cargo run -p chip-cli -- posts list
cargo run -p chip-cli -- posts clone grbl my_grbl --name "Shop GRBL"
```

---

## Documentation

- [**`docs/cli-reference.md`**](docs/cli-reference.md) ([**Searchable Web CLI Reference**](https://rk29.github.io/ChipCutter/cli-reference.html)) — **Auto-Generated `chipcutter` CLI Reference** introspected directly from `clap` covering every top-level command, nested subcommand, flag, default, value enum, exit code, environment variable, JSON contract, and end-to-end workflow recipe
- [**`docs/mcp-and-agents.md`**](docs/mcp-and-agents.md) ([**`skills/chipcutter-cli/`**](skills/chipcutter-cli/SKILL.md)) — **AI Agents, CLI Skill, & MCP Automation Guide** covering the full-parity `chipcutter-cli` Agent Skill, standalone `chipcutter mcp` (`stdio` & Streamable HTTP, read-only default + `--allow-write`), and the opt-in embedded desktop GUI MCP server with live 3D viewport capture, atomic Undo, and network bearer-token security
- [**`docs/samples/`**](docs/samples/README.md) — **Illustrated Sample Projects Gallery** with thumbnails of all 34 documented built-in STEP, Workholding, Modular Fixture Plate, Rotary Fixture, Per-Setup Oriented Stock, Physics & Measure/Reach, Undercut & 3D Deburr, Thread Mill, Mesh (`STL`/`OBJ`/`3MF`), 4th-Axis Rotary, Pure-2D (`DXF`/`SVG`), and V-Carve samples plus per-Setup and per-Operation completion simulation screenshots
- [**`docs/tutorials/`**](docs/tutorials/README.md) — Illustrated step-by-step Getting Started, 2.5D, Helical Thread Milling, Two-Sided Flip Workholding & Soft Jaws, Modular Fixture Plates & Probed-Pin WCS, Per-Setup Model & Stock Orientation, Off-Axis Rotary & Rotary Module Fixtures, Global Tool Library & `Auto (Derived)` Presets, GPU Simulation & Feedrate Optimization, 3D Edge Deburring, Undercut/T-Slot/Dovetail/Lollipop Milling, 3-Axis Surface, 4th-Axis Rotary, Machine Definitions, Model Orientation/Scaling, Tri-Dexel Simulation & Error Metrics, & Production Workflow tutorials (`00`–`33`)
- [**`ARCHITECTURE.md`**](ARCHITECTURE.md) — Architecture entry point & index into [`specs/01-architecture.md`](specs/01-architecture.md) and the full [`specs/`](specs/) design documentation
- [**`DEVELOPMENT.md`**](DEVELOPMENT.md) — Workspace layout, platform build prerequisites, native Linux/macOS/Windows setup, and headless CI instructions
- [**`specs/00-overview.md`**](specs/00-overview.md) — Product scope, non-goals, and full specification index (`00` through `13`)
- [**`specs/10-roadmap.md`**](specs/10-roadmap.md) — Concise phase roadmap linking to per-phase overviews and milestone plans in [`plans/`](plans/) (see [`PLANNING.md`](PLANNING.md))
- [**`BACKLOG.md`**](BACKLOG.md) — Standalone backlog of unscheduled candidate features for future phases
- [**`AGENTS.md`**](AGENTS.md) — Architectural invariants and contributor guidelines

---

## Verification & Testing

```bash
# Formatting, strict Clippy lints, and permissive license audit (deny.toml)
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo deny check

# Full unit, physical heightmap/Tri-Dexel oracle, offscreen wgpu, and golden CLI snapshot suite
cargo test --release --workspace

# Strict 3-driver BDD parity verification (in-process, cli, gui — 0 Not Yet Supported)
cargo run --release -p chip-bdd --bin bdd-report -- --driver all --fail-on-unsupported

# Headless Linux GUI launch + screenshot self-test (using Lavapipe + Xvfb)
WGPU_BACKEND=vulkan xvfb-run -a cargo run -p chip-gui -- --self-test-screenshot /tmp/preview.png
```

---

## License

Licensed under either of:

- **Apache License, Version 2.0** ([`LICENSE-APACHE`](LICENSE-APACHE) or <http://www.apache.org/licenses/LICENSE-2.0>)
- **MIT License** ([`LICENSE-MIT`](LICENSE-MIT) or <http://opensource.org/licenses/MIT>)

at your option. All third-party dependencies are verified permissive-only via [`deny.toml`](deny.toml) (`cargo deny check licenses`).

## Disclaimers

This is a personal project. The views, code, and opinions expressed here are my own and do not represent those of my current or past employers.

This software is currently, at best, alpha quality. Do not trust the output it generates without manually verifying it yourself. Using the generated gcode output could result in damage to your CNC machine.
