# 09 — Project Persistence, Headless CLI, & Testing Strategy

## Project Persistence (`chip-project`)

### 1. Human-Readable `.chip.toml` Format (`schema_version = 3`)
The primary project file is a clean, deterministic, Git-diff-friendly `.chip.toml` manifest (`ProjectDocument::CURRENT_SCHEMA_VERSION = 3`, auto-migrating `v1` and `v2` manifests in memory to `v3`):
- **Deterministic Ordering:** Maps and lists (including embedded `[[tools]]`) serialize in stable order so minor parameter edits produce minimal, readable `git diff`s.
- **Relative Asset Paths:** Imported `.step`/`.stp`, `.stl`/`.obj`/`.3mf`, `.dxf`, `.svg`, and custom `.ttf`/`.otf` paths are stored relative to the `.chip.toml` directory whenever under the same project tree (plus SHA-256 content hashes to detect external updates).
- **No Binary Blobs in `.chip.toml`:** Ephemeral cached toolpaths, Voronoi graphs, BVH trees, volumetric stocks, and tessellations are NOT dumped into `.chip.toml`.
- **Persisted `schema_version = 3` Project, Model, & Setup Fields:**
  - `ProjectDocument.machine_id: Option<String>` (omitted when `None`, defaulting to `"generic"`).
  - `ProjectDocument.workpiece_material: Option<ProjectMaterialSelection>` (*Phase 26*, omitted when `None`, defaulting to built-in `aluminum-6061-t6` for backward compatibility).
  - `ProjectDocument.avoid_regions: Vec<SharedAvoidRegion>` (omitted when empty) for reusable named keep-out zones referenced across operations and Setups.
  - `ModelEntry` supports both ISO STEP B-Rep solids and `.stl`/`.obj`/`.3mf` triangle meshes with optional `role` (`"part"` default/omitted vs. `"fixture"` for imported 3D workholding solids), `unit_override: Option<MeshUnitKind>` (omitted when `None`), and non-destructive `transform: ModelTransform` (`translate_mm`, `rotate_deg`, `scale`, omitted when identity).
  - `Setup.target_bodies: Vec<BodyId>`, optional `Setup.rotary: RotaryConfig` (omitted when disabled), `Setup.fixtures: Vec<FixtureBody>` (including `FixtureKind::FixturePlate` with grid-snapped pins & clamps, omitted when empty), `Setup.auto_avoid_fixtures_on_rapids` (default `true`, omitted when `true`), `Setup.emit_probe_datum_macro` (default `false`, omitted when `false`), `WcsOriginMode::FixtureDatumPin`, and `Setup.carryover_from_setup_id: Option<String>` (omitted when `None`)—preserving 100% lossless loading and minimal diffs on legacy projects.
- **Backward-Compatible Schema Migration (`v1 -> v2 -> v3`):**
  - `schema_version = 2` added optional `[[sketches]]` layers, Pure-2D (`models = []`) setups, `PocketStrategyKind::Adaptive(...)`, `RestMachiningConfig` (defaulting to `mode = { mode = "disabled" }`), and `OperationKind::VCarve` (`kind = "vcarve"`).
  - `schema_version = 3` added triangle-mesh models, `ModelEntry.{role, unit_override, transform}`, `ProjectDocument.{machine_id, avoid_regions}`, and `Setup.{target_bodies, rotary, fixtures, auto_avoid_fixtures_on_rapids, carryover_from_setup_id}`.
  - **100% Seamless Legacy Compatibility:** Loading any `schema_version = 1` or `2` `.chip.toml` or `.chipz` file migrates cleanly in memory to `schema_version = 3` with defaulted `sketches = []`, `avoid_regions = []`, `machine_id = None` (`"generic"`), and `rest_machining.mode = { mode = "disabled" }`, preserving identical generated toolpaths and G-code.

#### Example `.chip.toml` (`schema_version = 3`) Excerpt
```toml
schema_version = 3
project_name = "Front Panel & V-Carve Badge"
display_units = "millimeter"
machine_id = "generic"
models = [] # Optional for pure-2D router/panel projects

[[sketches]]
id = "sketch_1_panel"
name = "Panel Cutouts & Text"
anchor = { kind = "setup_xy", setup_id = "setup_1", plane_ref = "stock_top", z_offset = { value_mm = 0.0 } }
source_asset = { path = "vectors/panel_outline.dxf", sha256 = "...", format = "dxf", units = { mode = "millimeters" }, join_tolerance_mm = 0.05 }

[[sketches.entities]]
id = "ent_badge_title"
name = "Badge Title"
entity = { type = "text", content = "CHIPCUTTER V3", font = { kind = "builtin_sans_bold" }, cap_height = { value_mm = 12.0 } }

[[setups]]
id = "setup_1"
name = "Setup 1 — Sheet Top"
wcs_slot = "G54"
post_profile = "grbl"

[[setups.operations]]
id = "op_1_adaptive"
name = "Pocket Clearing"
kind = "pocket_2d"
tool_id = "t1_6mm_flat_3fl"

[setups.operations.passes.rest_machining]
mode = { mode = "disabled" }

[setups.operations.strategy]
strategy_kind = "pocket_2d"
strategy = { type = "adaptive", optimal_load = { expr = "tool_d * 0.2", value_mm = 1.2 } }

[[setups.operations]]
id = "op_2_vcarve"
name = "Badge Title V-Carve"
kind = "vcarve"
tool_id = "t8_6mm_60deg_vbit"

[setups.operations.strategy]
strategy_kind = "vcarve"
flat_depth = { value_mm = 2.0 }
clearing_tool_id = "t1_6mm_flat_3fl"
```

### 2. Portable `.chipz` Bundle Archive
For sharing self-contained bug reports, archiving shop jobs, or moving projects across machines:
- **File -> Export Portable Bundle (`.chipz`):** Creates a deterministic, zip-slip-safe ZIP archive (with cumulative decompression-byte and entry-count caps) containing:
  - `project.chip.toml`
  - `models/<imported_models>` (`.step`/`.stp`, `.stl`/`.obj`/`.3mf` target parts and imported 3D workholding fixture models, if any)
  - `vectors/<imported_dxf_or_svg_files>` (if referenced by `SketchLayer`s)
  - `fonts/<custom_font_files>` (`.ttf`/`.otf` if using non-bundled outline fonts)
  - `posts/<custom_post_profiles>.post.toml` (if using a non-builtin post)
  - `machines/<custom>.machine.toml` (if using a non-builtin machine definition)

---

## Headless CLI (`chip-cli`)
Binary name: `chipcutter` (26 top-level subcommands, providing full non-visual feature parity with the desktop GUI across scriptable authoring, analysis, generation, simulation, standalone G-code backplot verification, post-processing, profile management, and standalone MCP automation).

### Composable Noun-Verb Grammar

#### 1. Scriptable Project, Setup, Sketch, Operation, Keep-Out, & Workholding Authoring
| Subcommand | Purpose |
|---|---|
| `chipcutter project new \| info \| set-properties \| swap-machine \| add-model \| list-models \| remove-model \| save` | Creates new `.chip.toml` projects, inspects metadata/summaries (including honest `preset_match_summary` exact/family/mismatch counts), updates project name/units/workpiece material (with `--apply-presets` upgrading mismatched ops to physics-derived `auto` mode), swaps target machines with tool re-mapping, and attaches, lists (`list-models`, including per-body STEP summaries), or removes CAD/mesh models (honoring `--config-dir` and `--json`). |
| `chipcutter setup list \| inspect \| add \| duplicate \| remove \| reorder \| set-stock \| set-wcs \| set-model-pose \| list-parts \| set-part-pose \| set-rotary \| set-post \| set-target-bodies` | Authors and inspects clamping Setups (`G54`–`G59.3`), stock sizing modes (`FixedBox`, `RelativeBox`, `Cylinder`, `Pure2D`), WCS origins/orientations (including `--origin fixture-pin --fixture <id> --pin <id> --z-datum <...> --emit-probe-macro` and `setup inspect --json` `probed_pin_datum` summaries), per-setup model & multi-part rigid poses (`list-parts`, `set-part-pose` with `--model`, `--body`, `--include`/`--exclude`), 4th-axis rotary axes, post profiles, and target body filters. |
| `chipcutter sketch list \| inspect \| create \| add-rect \| add-circle \| add-slot \| add-polygon \| add-polyline \| add-bolt-circle \| add-text \| move-entity \| set-construction \| remove-entity \| rebuild \| extract-features` | Authors parametric 2D sketches (anchored on Setup XY or 3D planar faces), TrueType/Hershey typography, construction toggles, region planarization rebuilds, and 2.5D feature extraction validation. |
| `chipcutter op list \| inspect \| add \| edit (set \| set-tool) \| select \| suppress \| unsuppress \| duplicate \| remove \| reorder` | Full CRUD, geometry selection binding, global tool assignment (`--tool` resolving across project tools + unified `GlobalToolCatalog`), dynamic derived preset selection (`--preset auto` / `__auto_material__`), suppression, reordering (with Rest-machining DAG invalidation), and strategy parameter editing across all 18 machining strategies. |
| `chipcutter keepout list \| add \| edit \| remove \| link \| unlink \| apply-to-setup` | Authors reusable named `SharedAvoidRegion` keep-out zones, links/unlinks them to specific operations, and configures Setup-wide fixture avoidance. |
| `chipcutter workholding list \| add-vise \| add-vblock \| add-parallels \| add-block-123 \| add-clamp \| add-spoilboard \| add-plate \| add-pin \| add-plate-clamp \| add-rotary \| add-model \| remove \| flip-jig \| plate-flip-wizard \| soft-jaws` | Lists/resolves Setup workholding fixtures, adds parametric vises (generic & Inception Low Profile), V-blocks (`add-vblock`), matched machinist parallels (`add-parallels`), 1-2-3 setup blocks (`add-block-123`), toe clamps, spoilboards, SMW modular fixture plates (`add-plate`, including `smw-carvera-air-20mm` and `staggered-combined`/`staggered-rows` `+½ pitch X & Y` staggered grids) with grid-snapped dowel pins (`add-pin`) & low-profile bolt-down clamps (`add-plate-clamp`), 4th-axis rotary modules (`add-rotary`), or imported 3D fixture models (`add-model`), removes fixtures, generates symmetric Flip-Jig (`flip-jig`) and 3-setup Vise-to-Fixture-Plate Dowel Flip (`plate-flip-wizard`) workflows, and generates CNC soft-jaw setups and/or watertight 3D-printable `.stl` soft jaws (`soft-jaws --export-stl-dir`). |

#### 2. Geometry Import, Inspection, Measurement, Reach, & Machinability Analysis
| Subcommand | Purpose |
|---|---|
| `chipcutter inspect <file.step \| .stp \| .stl \| .obj \| .3mf \| .dxf \| .svg> [--units mm\|in] [--mesh-units auto\|mm\|in\|cm\|m\|ft\|um] [--svg-dpi 96] [--join-tol 0.05] [--json]` | Inspects a 3D STEP solid, triangle mesh (`.stl`/`.obj`/`.3mf`), or 2D DXF/SVG vector file, reporting detected units, bounding box, watertightness/topology diagnostics, layers, and entity/loop/open-chain counts. |
| `chipcutter measure <model \| project> [--setup <sel>] [--bore <id> \| --bores <a,b> \| --faces <a,b> \| --entities] [--units mm\|in] [--json]` | Performs exact `f64` Setup-WCS B-Rep/mesh geometric measurements: single cylindrical bore diameter/depth, bore-to-bore pitch & wall thickness, parallel-plane gap or dihedral angle, and measurable entity listings. |
| `chipcutter reach <project> [--setup <sel>] [--tool <id\|T#\|name> \| --op <id\|name>] [--json]` | Analyzes minimum internal corner radii, blocked narrow slots/holes, flute-length rub zones, and collet/stickout reach violations against the selected cutter. |
| `chipcutter advisor check \| fix <project> [--machine <id>] [--setup <sel>] [--op <sel>] [--strict] [--all] [-o <out.chip.toml>] [--json]` | Evaluates cutting physics (MRR, torque-derated spindle load, radial force, stepped-cantilever deflection, bending safety factor, `h_max`, helical bore hazards, and `preset_material_mismatch` warnings when an operation's authored preset mismatches the workpiece material) and applies typed 1-click `MachinabilityFix` actions (`advisor fix`, including `set_preset_id`). |
| `chipcutter import-mesh <input.stl \| .obj \| .3mf> -o <project.chip.toml> [--mesh-units auto\|mm\|in\|...] [--rot-x/--rot-y/--rot-z <deg>] [--scale <f>] [--y-up-to-z-up] [--center-xy] [--drop-z0]` | Imports a 3D triangle mesh (`.stl`, `.obj`, or `.3mf`) into a new `schema_version = 3` `.chip.toml` project with optional unit override and non-destructive initial transform. |
| `chipcutter transform-model <project.chip.toml> [-o <out.chip.toml>] [--rot-x/--rot-y/--rot-z] [--scale \| --scale-x/--scale-y/--scale-z] [--fit-size-x/--fit-size-y/--fit-size-z] [--move-x/--move-y/--move-z] [--y-up-to-z-up] [--center-xy] [--drop-z0 \| --align-top-z0] [--reset]` | Non-destructively rotates, scales, fits, or translates the primary 3D model (STEP or STL/OBJ/3MF) in a `.chip.toml` project and marks dependent operations `Dirty`. |
| `chipcutter import-2d <input.dxf \| input.svg> -o <project.chip.toml> [--project <existing.chip.toml>] [--units auto\|auto_in\|mm\|in\|cm] [--svg-dpi 96] [--join-tol 0.05] [--thickness 6.0]` | Creates a Pure-2D `.chip.toml` project (default sheet thickness `6.0 mm`) or appends a `SketchLayer` onto `--project` from a DXF/SVG file with gap healing and biarc fitting. |
| `chipcutter generate-sample-step <out.step> [--multi-feature \| --tilted \| --cam-torture \| --undercut-block \| --revision-v1 \| --revision-v2 \| --tutorial <slug>] [--project-out <job.chip.toml>] [--empty-project] [--machine <id>]` | Writes deterministic programmatic STEP/mesh/vector fixtures, any companion fixture assets (`SampleId::generate_fixture_assets()`, e.g., `31-step-stop-fixture.stl` for `reach-measure-bosses`), and optional seeded or empty starter `.chip.toml` jobs to disk. |

#### 3. Toolpath Generation, Validation, Simulation, Post-Processing, Reload, & Bundling
| Subcommand | Purpose |
|---|---|
| `chipcutter generate <project.chip.toml \| bundle.chipz> [--setup <sel>] [--op <sel>] [--emit-cl <cl.json>] [--json]` | Generates enabled operations in topological DAG wave order in parallel, reporting per-operation segment/motion/tab/timing summaries and optionally emitting structured CL-data JSON (`--emit-cl`). |
| `chipcutter validate <project.chip.toml \| bundle.chipz> [--generate] [--machine <id>] [--physics] [--strict-physics] [--json]` | Loads project + CAD/mesh/vector assets, checks SHA-256 / signature bindings, validates height/tool/parameter/DAG/machine-envelope invariants (optionally against `--machine <id>`), optionally runs cutting-physics machinability analysis (`--physics` / `--strict-physics`), and optionally generates all enabled toolpaths. |
| `chipcutter simulate <project.chip.toml \| bundle.chipz> [--setup <sel>] [--engine heightmap\|tri-dexel] [--backend auto\|gpu\|cpu] [--resolution standard\|fine\|ultra] [--tolerance <mm>] [--all-setups] [--smooth-preview] [--export-stock-stl <out.stl>] [--probe-ray <ox,oy,oz,dx,dy,dz>] [--verify-tabs] [--benchmark] [--json] [--report report.json]` | Runs headless Heightmap, volumetric Tri-Dexel, or 4th-axis Cylindrical stock removal & 6-rule crash/gouge/fixture verification with metrology at `±tolerance` (`0.05 mm` default), smooth preview mesh invariance checks, WCS ray probing, holding-tab bridge verification, STL stock export, and `--all-setups` volumetric carryover. |
| `chipcutter verify-gcode <program.nc \| .ngc> [--stock-box X,Y,Z \| --stock-cyl D,L] [--tool T#:spec]... [--tools-file <lib.tools.toml>] [--target <part.step\|.stl\|.obj\|.3mf>] [--machine <id>] [--engine tri-dexel\|heightmap] [--backend auto\|gpu\|cpu] [--resolution standard\|fine\|ultra] [--tolerance <mm>] [--export-stock-stl <out.stl>] [--report <out.json>] [--json]` | Parses any external RS274NGC/GRBL/LinuxCNC/Fanuc/Haas G-code file via `chip-gcode` and runs standalone volumetric Tri-Dexel (default) stock simulation and 6-rule crash/gouge verification with 1-based line provenance, optional reference target metrology, optional machine envelope checks, STL/JSON report export, and strict non-zero exit codes on parse errors or critical crashes. |
| `chipcutter build <project.chip.toml \| bundle.chipz> [-o <out_dir>] [--setup <name>] [--post <profile>] [--allow-warnings]` | Generates all enabled operations in topological DAG order, runs mandatory 6-rule crash/gouge/fixture verification (automatically promoting to volumetric `TriDexel` for multi-setup carryover and undercut ops/cutters: `SlotUndercut`, `Dovetail`, `Undercut3D`, `LollipopEndmill`, `SlotMill`, `DovetailCutter`), and writes `.nc`/`.ngc` G-code files + `build_summary.json`. |
| `chipcutter reload-step <project.chip.toml> [--step <revised.step>] [-o <out.chip.toml>] [--allow-needs-repick] [--json]` | Reloads a revised STEP file and associatively re-binds Setup WCS, face-anchored `SketchLayer`s, and Operation selections while preserving `ModelEntry.transform`. |
| `chipcutter bundle pack <project.chip.toml> -o <out.chipz> [--allow-external-assets]` / `unpack <archive.chipz> -o <dir>` | Packs or safely extracts deterministic, zip-slip-hardened `.chipz` archives (including `models/`, `vectors/`, `fonts/`, `posts/`, and `machines/`), blocking out-of-project asset exfiltration unless `--allow-external-assets` is passed. |

#### 4. Tool Libraries, Machine Definitions, & Post-Processor Profiles
| Subcommand | Purpose |
|---|---|
| `chipcutter tools list \| inspect \| add \| edit \| duplicate \| remove \| prune-unused \| sync-from-machine \| add-preset \| preset <add\|delete> \| import-fusion \| calc \| match-preset \| materials (list-materials)` | Full CRUD on project or unified global tool libraries (`tools list --machine <id> [--preferred-only]` aggregating user + all built-in tools with machine-preferred tagging), cutting preset management (`add-preset` / `preset add` with canonical `--material-id` validation and `--derive` physics synthesis), coupled SFM/RPM/chipload & radial chip-thinning calculator (`calc`), honest workpiece material preset matching (`match-preset` reporting `quality` `exact`/`family_fallback`/`mismatch`, canonical `material_id`, and `--derive-if-mismatch`; `materials` / `list-materials` listing all 13 built-in materials), and Fusion 360 `.json`/`.tools` (ZIP) import. |
| `chipcutter machines list \| inspect \| clone \| edit \| delete \| export \| import [--config-dir <dir>] [--json]` | Lists, inspects, clones (into user config space), edits, deletes (custom-only, enforcing read-only built-in guards), exports, and imports `.machine.toml` CNC machine definitions and their scoped tool libraries. |
| `chipcutter posts list \| inspect \| clone \| edit \| delete \| export \| import [--config-dir <dir>] [--json]` | Lists, inspects, clones (into user config space), edits, deletes (custom-only, enforcing read-only built-in guards), exports, and imports `.post.toml` post-processor profiles. |
| `chipcutter list-posts` | Backward-compatible alias for `chipcutter posts list`. |

### Machine-Readable `--json` Output Contract
- Authoring (`project`, `setup`, `sketch`, `op`, `keepout`, `workholding`), analysis (`inspect`, `measure`, `reach`, `advisor`), pipeline (`generate`, `validate`, `simulate`, `reload-step`), and profile (`tools`, `machines`, `posts`) commands accept `--json` to emit deterministic `serde_json` documents on `stdout` without human-formatted progress chatter, paired with stable process exit codes (`0` on success, non-zero on validation/physics/crash/CLI failure).
- Structured JSON outputs are consumed directly by external automation pipelines and by `chip-bdd`'s `CliDriver` (`chip_cli::run_from_args`), ensuring CLI schemas stay continuously exercised by the full behavioral test suite.

### Config Isolation (`--config-dir` / `CHIPCUTTER_CONFIG_DIR`)
- User-scoped machine definitions (`machines/*.machine.toml`), custom post profiles (`posts/*.post.toml`), and global tool libraries default to the OS user configuration directory (e.g., `~/.config/chipcutter` on Linux).
- Setting `CHIPCUTTER_CONFIG_DIR=<dir>` (honored globally by `chip_tools::preset_store`) or passing `--config-dir <dir>` on `posts`, `machines`, `tools`, or `project` subcommands redirects all user-profile reads and writes into an isolated directory—preventing CI jobs, scripts, and BDD runs from ever mutating `$HOME/.config/chipcutter` while keeping built-in profiles strictly read-only.

### Windows `768 KiB` Stack-Size Boxing Convention
- Windows binaries default to a `1 MiB` main-thread stack; unoptimized debug builds with large `clap` derive enums can otherwise overflow the stack during argument parsing.
- Every `Commands` variant in `crates/chip-cli/src/cli.rs` MUST wrap nested subcommand enums (`Box<ProjectCommands>`, `Box<OpCommands>`, etc.) and argument structs (`Box<SimulateArgs>`, `Box<GenerateArgs>`, etc.) on the heap, and every command dispatcher MUST be annotated `#[inline(never)]`.
- Enforced continuously by the debug-mode unit test `cli_parser_fits_inside_small_windows_stack` (`cargo test --locked -p chip-cli --bin chipcutter`), which asserts:
  - `std::mem::size_of::<Cli>() <= 64` bytes
  - `std::mem::size_of::<Commands>() <= 32` bytes
  - `Cli::command().debug_assert()` and representative invocations across every subcommand parse cleanly inside a dedicated `768 KiB` stack thread.

---

## Verification & Testing Strategy
Every crate in the 21-crate workspace enforces layered automated verification:

1. **Core Kernel Unit & Property Tests (`chip-math`, `chip-bvh`, `chip-geom2d`, `chip-stock`, `chip-sketch`, `chip-tools`, `chip-post`):**
   - Expression parser, recursion/token DoS bounds, and mixed-unit round-trip accuracy (`1/4 in == 6.35 mm`).
   - Flat SAH BVH raycast / closest-point / drop-cutter / push-cutter queries (`chip-bvh`), exact 2D arc-preserving offsetting, boolean `RegionSet2D`, and Voronoi medial-axis extraction (`chip-geom2d`), plus flat fixed-`K` Tri-Dexel / Heightfield / Cylindrical stock kernels and crease-preserving mesh skinning (`chip-stock`).
   - DXF bulge/block parsing, SVG DPI/transform flattening, cubic Bézier biarc approximation error $\le \text{tol}$, gap-healing chainer, TrueType island classification, and Hershey stroke metrics (`chip-sketch`).
   - All **11** cutter `AnalyticCutterEnvelope` geometries (including `TaperedBallEndmill`, `flute_length_mm`-reconciled `Conical`, canonical `revolved_profile()`, and non-monotonic `ThreadMill`, `LollipopEndmill`, `SlotMill`, `DovetailCutter`), machine definition (incl. Carvera `T27`/`T28`) & Fusion `.tools` ZIP import invariants (`chip-tools`), and post-processor modal/splitting/injection-safety invariants (`chip-post`).
2. **Synthetic 3D STEP, Triangle Mesh, Workholding, & 2D Vector Fixture Suites (`chip-cad`, `chip-sketch`, `chip-cam`, `chip-project`):**
   - Prismatic torture block, tilted WCS block, `v1 -> v2` revised STEP pair, watertight STL/OBJ/3MF sculpted & rotary shafts, multi-blade overhanging helical-loft fixtures, undercut/deburr block, threaded manifold, synthetic DXF/SVG vector fixtures, and cutting-area / keep-out / overhang-safety suites (`strategies_invariants`, `surface3d_quality_m57`, `m72_overhang_safety`, `m74_finishing_overhangs`, `m80_machining_boundary`, `m82_cutting_area_25d`, `m85_avoid_keepout_regions`).
3. **Physical Invariant, CPU-vs-GPU Parity, & Metrology Benchmarks (`chip-stock`, `chip-sim`, `chip-project`):**
   - Generated toolpaths across 2.5D, Adaptive/Rest, V-Carve/Inlay, 3-axis surfacing, 4th-axis rotary (indexed, wrapped, simultaneous), thread milling, deburring, and undercuts are verified across **Heightmap**, volumetric **Tri-Dexel**, and 4th-axis **Cylindrical** engines (with **GPU-vs-CPU differential parity** when `gpu-compute` is enabled) asserting:
     - **All 6 physical crash/gouge/fixture verification rules:** zero rapid-into-stock collisions, zero target model gouges, zero flute/shank/relieved-neck rubs, zero holder/chuck collisions, zero non-center-cutting plunges, and zero **Rule 6 `FixtureCollision`** strikes against vises/clamps/spoilboards/keep-outs (`workholding_e2e`, `expanded_machining_e2e`, `helical_loft_overhang_e2e`, `m73_indexed_carryover`).
     - **Quantitative Metrology Regression Benchmarks (`quality_benchmarks`):** hard bounds on error volume, `RMS`, `max_gouge_mm`, `gouge_volume_mm3`, and `in_tolerance_surface_pct` across 2.5D Adaptive/Rest, 3-axis finishing, 4th-axis rotary, and thread-milling jobs.
4. **Golden G-Code Snapshots & Sample / Documentation Parity (`chip-cli`, `chip-project`, `chip-gui`):**
   - Byte-pinned **`v1`–`v4` golden snapshots** in `crates/chip-cli/tests/golden/` for GRBL (`.nc`) and LinuxCNC (`.ngc`) covering the v1 torture block, v2 Adaptive + Rest Machining and V-Carve/Inlay, v3 3-axis mesh surfacing and 4th-axis rotary (indexed, wrapped, simultaneous), and v4 helical thread milling.
   - End-to-end sample coverage (`samples_coverage_e2e`) and GUI/documentation parity (`docs_samples_parity` in `chip-gui`) verifying all **34 documented built-in `--sample` slugs** (`33` `SAMPLE_CATALOG` gallery cards + `revision-v2`), all **34 illustrated tutorials** (`00`–`33`), starter assets, `docs/index.html`, and `docs/progression.html` stay 100% synchronized and every built-in sample loads, generates, simulates with zero critical errors, and matches its published `docs/samples/<slug>.md` page and screenshot assets.

---

## Phase 34 (Completed — M128–M131) — Schema v3 Additions, Alias Resolution, & CLI Parity

1. **Backward-Compatible `schema_version = 3` Persistence:**
   - `Setup.model_transform: SetupModelTransform` (`rotate_deg: [f64; 3]`, `translate_mm: [f64; 3]`, `#[serde(default, skip_serializing_if = "SetupModelTransform::is_identity")]`) and `Setup.stock_transform: StockTransform` (`rotate_deg: [f64; 3]`, `translate_mm: [f64; 3]`, `#[serde(default, skip_serializing_if = "StockTransform::is_identity")]`) remain omitted on identity setups so existing `.chip.toml` files diff cleanly and load identically.
   - `FixtureKind::RotaryModule` (`type = "rotary_module"`, `preset = "carvera_air_4th_axis" | "makera_z1_4th_axis" | "custom"`) persists inside `Setup.fixtures`.
   - `FixturePlatePreset::SmwMetric20mm` defaults newly created plates to `hole_pattern = "staggered_combined"`, while legacy `.chip.toml` files carrying explicit `hole_pattern = "alternating_checkerboard"` deserialize verbatim.
   - Built-in machine ID `"carvera-z1"` keeps its canonical ID while updating its display name to `"Makera Z1"` and accepting friendly alias `"makera-z1"` in `resolve_machine_definition_in` (without shadowing custom user machines).
2. **CLI Additions (`chip-cli`, preserving Windows `768 KiB` stack boxing):**
   - `chipcutter workholding add-rotary <project> --preset carvera-air|makera-z1|custom [--chuck 3-jaw|4-jaw] [--jaws forward|reverse] [--setup <sel>] [--axis x|y|z] [--chuck-end negative|positive] [--tailstock | --no-tailstock] [--base-plate | --no-base-plate] [--clearance <mm>] [-o <out>] [--json]`
   - `chipcutter setup set-model-pose <project> [--setup <sel>] [--rot-x/--rot-y/--rot-z <deg>] [--rot-axis <x,y,z> --rot-angle <deg>] [--move-x/--move-y/--move-z <mm>] [--y-up-to-z-up] [--center-xy] [--drop-z0 | --align-top-z0] [--reset] [-o <out>] [--json]`
   - `chipcutter transform-model <project> [--setup <sel>] ...` (targets `Setup.model_transform` when `--setup` is given; retains project-level `ModelEntry.transform` behavior when omitted).
   - `chipcutter setup set-stock <project> ... [--rot-x/--rot-y/--rot-z <deg>] [--rot-axis <x,y,z> --rot-angle <deg>] [--move-x/--move-y/--move-z <mm>] [--reset-transform]`
   - `chipcutter setup inspect --json` emits `model_transform` and `stock_transform` alongside oriented stock geometry metadata.

---

## Phase 36 (Completed — M136–M140) — CLI Reference Parity, Agent Skill, & Standalone MCP Server

See [`specs/13-mcp-automation.md`](13-mcp-automation.md) for the complete protocol, security, and parity specification:

1. **Auto-Generated Website CLI Reference (`chip_cli::docgen`, M136):**
   - Pure-Rust `Cli::command()` introspection emits deterministic, searchable `docs/cli-reference.html` and companion `docs/cli-reference.md` via `cargo run --locked -p chip-cli --example generate_cli_docs`, locked in by `crates/chip-cli/tests/cli_docs_parity.rs` (zero drift on subcommands, flags, defaults, and value enums).
2. **Full-Parity CLI Agent Skill (`skills/chipcutter-cli/`, M137):**
   - Ships `SKILL.md` + 7 modular domain `references/*.md` sheets verified by `crates/chip-cli/tests/cli_skill_parity.rs` asserting 100% non-hidden `Cli::command()` subcommand coverage, link integrity, and an executed Pure-2D recipe smoke test.
3. **Standalone Headless MCP Server (`chipcutter mcp`, M138; read-only mode retired in Phase 61):**
   - Adds boxed `Commands::Mcp(Box<McpArgs>)` (bringing `chipcutter` from `24` → `25` top-level subcommands while preserving `size_of::<Cli>() <= 64`, `size_of::<Commands>() <= 32`, and the Windows `768 KiB` stack guard):
     - `chipcutter mcp [--transport stdio|http] [--host 127.0.0.1] [--port 7842] [--project <path>] [--config-dir <dir>] [--token <tok>]`
   - **Tool Annotations & Workspace Confinement:** All 56 core tools, 7 static resources, 2 resource templates, and 4 guided prompts are directly available over `stdio` and Streamable HTTP while preserving standard MCP `ToolAnnotations::read_only_hint` metadata, workspace path-traversal confinement, `validate_safe_output_filename`, and zip-slip guards.
   - **Configurable Port & Network-Bind Auth Guard:** Standalone HTTP defaults to `127.0.0.1` on configurable port `7842` (with clear port-in-use diagnostics). Binding `--host` to any non-loopback IP (`!ip.is_loopback()`, e.g., `0.0.0.0`) strictly requires a non-empty bearer token (`--token` / `CHIPCUTTER_MCP_TOKEN`), enforced in `chip-mcp`'s `HttpServerConfig::validate()` and CLI validation.
   - Shares 100% of `chip-mcp`'s JSON-RPC 2.0 protocol, transport security guards, tool/resource/prompt catalog, and `McpSessionExecutor` with `chip-gui`'s opt-in embedded MCP server (M139, default port `7843`).

---

## Phase 37 (Completed — M141–M143) — Built-In Sample Asset URI Persistence & Expanded Workholding CLI Parity

1. **Built-In Sample Asset URIs (`builtin://sample/<slug>/<asset>`) & `.chipz` Materialization (M143):**
   - Provides a zero-new-dependency allowlisted URI scheme `builtin://sample/<canonical_slug>/<asset_filename>` in `chip-fixtures` (`crates/chip-fixtures/src/builtin_uri.rs`: `format_builtin_sample_uri`, `parse_builtin_sample_uri`, `resolve_builtin_sample_asset_bytes`) integrated into `chip-project`'s `[dependencies]` (strictly Layer 1 → Layer 5, cycle-free).
   - Opening a built-in sample in memory (`chip-demos`) populates `builtin://sample/<slug>/<asset>` on primary 3D `ModelEntry.path`, preloaded fixture models (such as `builtin://sample/reach-measure-bosses/31-step-stop-fixture.stl`), and 2D vector `SketchLayer.source_asset.path` (while `chipcutter generate-sample-step` continues writing concrete relative disk paths when exporting starter files to disk).
   - `normalize_project_paths_for_save` (in both `chip-gui` and `chip-mcp`) preserves `builtin://` URIs untouched when saving `.chip.toml`, and `read_project_asset_bytes` resolves them transparently across `chip-gui`, `chip-cli`, `chip-mcp`, and `chip-project` validation without requiring files on disk.
   - `pack_chipz_bundle_with_options` treats `builtin://` URIs as trusted internal assets (never flagged by external-asset checks) and **materializes concrete bytes** into `models/<filename>` or `vectors/<filename>` inside the `.chipz` ZIP archive, rewriting bundled `project.chip.toml` references to portable relative archive paths so exported `.chipz` bundles remain 100% self-contained.
2. **Backward-Compatible `schema_version = 3` Workholding Persistence (M141):**
   - Persists `FixtureKind::VBlock` (`type = "v_block"`), `FixtureKind::ParallelsPair` (`type = "parallels_pair"`), `FixtureKind::SetupBlock123` (`type = "setup_block123"`), and optional `preset` / `jaw_mode` / low-profile body fields on `FixtureKind::ViseJaws` (omitted when `VisePreset::Generic` defaults apply so existing `.chip.toml` files diff cleanly).
3. **Workholding CLI Additions (`chip-cli`, preserving Windows `768 KiB` stack boxing, M142):**
   - `chipcutter workholding add-vise <project> [--preset generic|inception-low-profile] [--jaw-mode serrated|step-smooth-3mm] [--include-body [true|false]] ...`
   - `chipcutter workholding add-vblock <project> [--axis x|y] [--v-angle 90] [--width <mm>] [--length <mm>] [--height <mm>] [--groove-depth <mm>] [--pair-count 1|2] [--pair-spacing <mm>] [--stock-profile round|square-diamond] [--seat-mode auto|explicit-z] [--bridge-clamp [true|false] | --no-bridge-clamp] [--setup <sel>] [-o <out>] [--json]`
   - `chipcutter workholding add-parallels <project> [--preset thin-eighth|thin-3mm|heavy-quarter|heavy-6mm|custom] [--axis y|x] [--width <mm>] [--height <mm>] [--length <mm>] [--auto-space [true|false] | --spacing <mm>] [--setup <sel>] [-o <out>] [--json]`
   - `chipcutter workholding add-block-123 <project> [--standard imperial|metric] [--orientation 1-up|2-up|3-up] [--layout single|riser-pair|end-stop] [--x <mm>] [--y <mm>] [--pair-spacing <mm>] [--yaw <deg>] [--setup <sel>] [-o <out>] [--json]`
   - `chipcutter workholding soft-jaws <project> ... --bolt-pattern inception-low-profile`
   - Synchronized with `docs/cli-reference.{html,md}` (`cli_docs_parity`) and `skills/chipcutter-cli/` (`cli_skill_parity`).

---

## Phase 42 (Completed — p42-m2–p42-m6) — Multi-Model Persistence, Multi-Part CLI Parity, & `chipcutter verify-gcode`

1. **Backward-Compatible Multi-Model `.chip.toml` / `.chipz` Persistence (`p42-m2`):**
   - Adds optional `#[serde(default, skip_serializing_if = ...)]` fields under `schema_version = 3`: `Setup.part_placements: Vec<SetupPartPlacement>` (`model_id`, optional `body_index`, `included`, rigid `transform: SetupModelTransform`), `SelectionBinding.model_id: Option<String>`, and `SolidBody.step_entity_id: Option<u64>`.
   - Existing single-model `schema_version = 1 / 2 / 3` manifests with empty `part_placements` and `model_id: None` load and execute identically with zero golden drift. `.chipz` packing/unpacking (`pack_chipz_bundle_with_options`) bundles all project `models/*` entries (including multiple STEP/mesh parts alongside fixtures) cleanly.
2. **Multi-Model & Multi-Body CLI Commands (`chip-cli`, `p42-m3`):**
   - Migrates all CLI commands from single-model `load_primary_cad_for_project` onto unified `load_project_part_cads` + `compose_setup_cad_document`.
   - Adds and extends:
     - `chipcutter project list-models <project> [--json]` — lists all project models with roles, transforms, and per-body STEP solid summaries.
     - `chipcutter inspect <file.step> --json` — includes structured `bodies` array (`body_index`, `name`, `step_entity_id`, `face_count`, `edge_count`, `aabb_mm`).
     - `chipcutter setup list-parts <project> [--setup <sel>] [--json]` — reports effective Setup part placements, inclusion flags, and composed bounding boxes.
     - `chipcutter setup set-part-pose <project> --model <id> [--body <idx>] [--setup <sel>] [--include | --exclude] [--rot-x/--rot-y/--rot-z <deg>] [--rot-axis <x,y,z> --rot-angle <deg>] [--move-x/--move-y/--move-z <mm>] [--center-xy] [--drop-z0 | --align-top-z0] [--reset] [-o <out>] [--json]`
     - `chipcutter transform-model <project> [--model <id>] ...`, `chipcutter reload-step <project> [--model <id>] ...`, and `chipcutter op select <project> [--model <id>] ...` — scope mutations, reloads, and B-Rep bindings to a specific model in multi-model projects.
3. **Standalone G-Code Backplot CLI (`chipcutter verify-gcode`, `p42-m5`):**
   - Adds boxed `Commands::VerifyGcode(Box<VerifyGcodeArgs>)` (bringing `chipcutter` from `25` → `26` top-level subcommands while strictly preserving `size_of::<Cli>() <= 64`, `size_of::<Commands>() <= 32`, and the Windows `768 KiB` stack guard).
   - Defaults to volumetric `TriDexel`, supports `--stock-box` / `--stock-cyl` / `--stock-origin`, repeatable `--tool T#:spec`, `--tools-file`, `--target` (STEP/STL/OBJ/3MF reference solid), `--machine`, `--engine`, `--backend`, `--resolution`, `--tolerance`, `--export-stock-stl`, `--report`, and `--json`, exiting non-zero on parse errors or any critical 6-rule crash/gouge diagnostic.
   - Synchronized with `docs/cli-reference.{html,md}` (`cli_docs_parity`) and `skills/chipcutter-cli/` (`cli_skill_parity`).

---

## Phase 47 (Completed — p47-m1, p47-m4) — Instancing, Sheet Nesting, & Shared Holding Tabs Persistence & CLI Parity

1. **Backward-Compatible `schema_version = 3` Persistence:**
   - Adds optional `#[serde(default, skip_serializing_if = ...)]` fields for `Setup.part_patterns: Vec<PartPatternSpec>`, `SetupPartPlacement.{instance_id, pattern_id, mirror_x, mirror_y}`, `GeometrySelectionItem::PartOuterSilhouettes { part_keys }`, and `HoldingTabsConfig.{shared_tabs, shared_tab_max_gap_mm}`—preserving lossless `schema_version = 1 / 2 / 3` `.chip.toml` and `.chipz` round-trip compatibility with zero golden drift.
2. **CLI Pattern, Nesting, & Shared-Tab Commands (`crates/chip-cli/src/commands/setup/nesting_patterns.rs`, `commands/op/`, `p47-m1`, `p47-m4`):**
   - `chipcutter setup pattern-parts <project> [--setup <sel>] (--rect ... | --polar ... | --mirror ... | --clear <id>) [-o <out>] [--json]`
   - `chipcutter setup set-part-pose <project> --model <id> [--body <idx>] [--instance <id>] [--mirror-x [true|false]] [--mirror-y [true|false]] ...` (with `<model>[:<body>][#<instance_id>]` selectors)
   - `chipcutter setup nest-sheet <project> [--setup <sel>] --sheet-width <mm> --sheet-height <mm> [--margin <mm>] [--spacing <mm>] [--tool-diameter <mm>] [--grain locked|grain-parallel|orthogonal|angle-step] [--angle-step <deg>] [--allow-mirror] [--sync-stock] [--qty <part=N>...] [-o <out>] [--json]`
   - `chipcutter op configure <project> ... [--part-outer-silhouettes] [--shared-tabs [true|false]] [--shared-tab-max-gap <mm>]`
   - Preserves Windows `768 KiB` CLI stack boxing (`size_of::<Cli>() <= 64`, `size_of::<Commands>() <= 32`) and full `docs/cli-reference.{html,md}` (`cli_docs_parity`) + `skills/chipcutter-cli/` (`cli_skill_parity`) parity.

---

## Phase 49 (Completed — p49-m1, p49-m4) — `TaperedBallEndmill` Serde Contract & Tapered Cutter CLI Parity

1. **Additive Zero-Migration `CutterGeometry::TaperedBallEndmill` Serde Contract (`p49-m1`):**
   - Serializes as `type = "tapered_ball_endmill"` (`tip_diameter_mm`, `taper_angle_deg`, `flute_length_mm`, `overall_length_mm`, `shank_diameter_mm`, `flutes`) under existing `.chip.toml` (`schema_version = 3`) and `.tools.toml` (`schema_version = 1`) formats with 100% lossless backward compatibility for all existing `BallEndmill` and `ChamferMill` projects.
2. **CLI Tool & Backplot Tapered Flags (`crates/chip-cli/src/commands/{tools/geometry.rs, verify_gcode.rs}`, `p49-m4`):**
   - Extends `chipcutter tools add` and `chipcutter tools edit` with `--type tapered-ball`, `--tip-diameter <mm>`, `--taper-angle <deg>`, and `--included-angle <deg>` (alongside `tools list --machine <id> --preferred-only --json` and `tools inspect --machine <id> --json`).
   - Extends `chipcutter verify-gcode --tool T#:spec` to parse tapered-ball (`tapered-ball:tip=<mm>:taper=<deg>:shank=<mm>:flute=<mm>`) and angled chamfer specs (`chamfer:dia=<mm>:angle=<deg>:tip=<mm>`) and emit full `tip_diameter_mm`, `taper_angle_deg`, and `included_angle_deg` fields in `--json` resolved tool tables.
   - Synchronized with `docs/cli-reference.{html,md}` (`cli_docs_parity`) and `skills/chipcutter-cli/` (`cli_skill_parity`), preserving `size_of::<Cli>() <= 64` and the Windows `768 KiB` stack guard.

---

## Phase 50 (Completed — p50-m2–p50-m6) — Canonical Placement Resolution, Shared Domain Parsers, Unified Sample Catalog, & Backplot Header JSON Parity

1. **Generalized Multi-Part Placement Resolution & Unified Limit/Workholding Validation (`chip-project`, `p50-m3`, `p50-m5`):**
   - Generalizes `ProjectDocument::effective_setup_part_placements` and `seed_setup_part_placements` over `BTreeMap<String, impl Borrow<CadDocument>>` (plus split-borrow helpers `effective_placements_for_setup_parts` and `seed_setup_part_placements_for_parts`), ensuring newly added models remain excluded on setups with explicit `part_placements` across GUI, CLI, and MCP.
   - Consolidates `chip-project/src/validation.rs` and `backplot.rs` onto shared `MachineDefinition` travel/spindle/feed checks and `chip-cam::workholding` fixture parameter/duplicate-offset rules.
2. **Canonical CLI Parsers, Dynamic Sample Catalog, & `verify-gcode --json` Header Metadata (`chip-cli`, `chip-demos`, `p50-m4`–`p50-m6`):**
   - Routes `chip-cli` tool/op/setup/sketch/vector commands through canonical domain builders and parsers (`CutterKind::from_slug`, `CutterGeometry::default_for_kind`, `OperationKind::parse_slug`, `StrategyParams::set_stepover`, `BoxAnchor27::parse`, `HeightSpec::parse`, `WorkOffsetSlot::parse`, `DisplayUnit::parse`, `VectorImportUnits::parse`), achieving 100% parsing and error-rejection parity with `chip-mcp`.
   - Drives CLI built-in sample generation and tutorial listings dynamically from `chip_demos::SampleId` / `SAMPLE_CATALOG` (eliminating hardcoded lists and gallery slug drift), and extends `chipcutter verify-gcode --json` `parse_summary` with optional `wcs_origin_hint`, `safe_clearance_z_mm`, and `safe_retract_z_mm` fields while preserving `size_of::<Cli>() <= 64` and `cli_docs_parity` / `cli_skill_parity`.

---

## Phase 52 (Completed — p52-m3–p52-m4) — Segmented STL/Mesh 2.5D Feature Inspection in `chipcutter inspect`

- **CLI `inspect` Mesh 2.5D Feature Reporting (`crates/chip-cli/src/commands/inspect.rs`, `p52-m4`):**
  - Loads `.stl`, `.obj`, and `.3mf` inputs via `chip_cad::load_mesh_cad_document` (with automatic 2.5D feature extraction enabled by default) and extends both human-readable terminal output and `--json` payloads with extracted `face_count`, `planar_faces`, `horizontal_planar_faces`, `vertical_planar_faces`, `internal_hole_faces`, `external_cylinder_faces`, `logical_hole_count`, `loop_count`, `edge_count`, `line_edges`, `arc_edges`, `other_edges`, `internal_holes[]`, and `external_cylinders[]` (each reporting `face_id`, `diameter_mm`, `center_mm`, `axis`, and `is_internal`) while preserving 100% backward compatibility for all existing mesh topology/bounds fields and `schema_version = 3` `.chip.toml` manifests.

---

## Phase 53 (Completed — p53-m3, p53-m5) — `ProjectSession` Lifecycle Parity & `chipcutter setup rename`

- **Unified Setup & Operation Lifecycle Execution (`crates/chip-cli/src/commands/{setup/crud.rs, op.rs}`):**
  - Routes `setup add|duplicate|remove|reorder|rename` and `op add|suppress|unsuppress|duplicate|remove|reorder` through one-shot `ProjectSession::execute(ProjectCommand)` invocations, eliminating duplicated WCS slot allocation, downstream carryover cleanup, and Rest Machining invalidation code.
  - Emits structured `cleared_carryover_setup_ids` on `setup remove --json` and `invalidated_op_ids` on `op suppress|unsuppress|duplicate|remove|reorder --json` directly from `CommandOutcome` (matching `op edit --json`).
- **New `chipcutter setup rename` Subcommand (`crates/chip-cli/src/commands/setup/{args.rs, crud.rs}`):**
  - Closes the CLI setup-rename parity gap (`chipcutter setup rename <project> --setup <id|index> --name <title> [--output <path>] [--json]`), enforcing the exact same trimmed non-blank `CommandError::EmptyName` rejection and clean-operation hash preservation as desktop GUI and MCP, synchronized with CLI reference docs (`cli_docs_parity`) and the `chipcutter-cli` Agent Skill (`cli_skill_parity`).

---

## Command-Driven CLI Measurement & Inspection Parity (`p54-m3`, `p54-m10`)

- **Modular `commands/sketch/` Split & Prober Retirement:** Splits `crates/chip-cli/src/commands/sketch.rs` into focused submodules (`mod.rs`, `args.rs`, `inspect.rs`, `author.rs`, `import.rs`, every file `< 2,000` LOC) and retires all duplicated simulated-stock ray/tab/rotary-U probers from `validate_sim_build.rs` in favor of `ProjectSession::query(ProjectQuery::ProbeSimulatedStock)`.
- **Extended & New CLI Measurement Subcommands (100% Backed by `ProjectSession::query`):**
  - `chipcutter inspect <file> [--topology] [--seed-face <id>] [--json]` — emits full `CadModelInspectionReport` including per-face outward normals, inner loops, periodic seam closure, and topology expansion preview.
  - `chipcutter measure <project> ...` — extended for single planar face, edge, vertex, sketch entity, mesh point, `--simulated-stock` (`--point`, `--ray`, `--verify-tabs`, `--groove`, `--rotary-u-zones`, `--backend`, `--initial-stock-from-part`), and `--setup-clearances`.
  - `chipcutter setup inspect <project> [--setup <sel>] [--json]` — delegates to `ProjectQuery::InspectSetup`.
  - `chipcutter op inspect-toolpath <project> --setup <sel> --op <sel> [--clearances] [--json]` *(NEW)* — delegates to `ProjectQuery::InspectToolpath`.
  - `chipcutter sketch inspect <project> --sketch <id> [--measure-pair <a,b>] [--setup <sel>] [--json]` — delegates to `ProjectQuery::InspectSketch`.
  - `chipcutter tools inspect <tool_id> [--probe-dz <mm>...] [--json]` *(NEW/extended)* — delegates to `ProjectQuery::InspectToolProfile`.
  - Synchronized with `docs/cli-reference.{html,md}` (`cli_docs_parity`) and `skills/chipcutter-cli/` (`cli_skill_parity`), preserving `size_of::<Cli>() <= 64`, `size_of::<Commands>() <= 32`, and the Windows `768 KiB` stack guard while ratcheting `chip-cli`'s `let mut proj` ceiling from `66 -> 51`.

---

## Core CAM Editing Command Parity & Zero `legacy_doc_mut` (`p55-m3`, `p55-m5`)

- **Command-Backed Setup, Keep-Out, Operation, & Advisor Subcommands (`crates/chip-cli/src/commands/{setup/, keepout.rs, op.rs, advisor.rs}`):**
  - Routes `setup wcs|stock|rotary|post|carryover|pin`, `keepout create|edit|remove|suppress|unsuppress|reorder|link|unlink|apply-all|clear-all`, `op add|edit|select|tabs|materialize-preset`, and `advisor fix` exclusively through one-shot `ProjectSession::execute(ProjectCommand)` invocations—retiring the duplicate `mark_setup_and_carryover_dirty` helper in `setup/mod.rs`, retiring throwaway `UndoHistory::default()` instances, and retiring the CLI keep-out `.suppressed =` allowlist entry.
  - Closes cross-surface defects: preserves `OperationStatus::Clean` on untouched operations during `op edit`, validates tool compatibility and material preset matching on tool edits, skips suppressed operations during `advisor fix`, enforces negative-margin/empty-selection/cycle/pin validation uniformly, and emits additive `invalidated_setup_ids` / `invalidated_op_ids` fields in `--json` responses directly from `CommandOutcome`.
- **Zero-Slack Encapsulation Ratchet:** Drops `chip-cli` `legacy_doc_mut()` to **`0`**, `legacy_doc_and_history_mut()` to **`0`**, `&mut ProjectDocument` to **`3`**, and `let mut proj` to **`39`** (`42` total, down from `57`), leaving only `crates/chip-cli/src/commands/generate.rs` in `NON_LIFECYCLE_ALLOWLIST`.

---

## Workholding, Placement, Pattern, & Sheet Nesting CLI Command Parity (`p56-m3`, `p56-m5`)

- **Zero Direct Sites in `commands/workholding*.rs` and `commands/setup/*.rs`:**
  - Routes all `24` D4 + D5 CLI handlers (`workholding add-vise|add-vblock|add-parallels|add-123-block|add-plate|add-rotary|add-model|add-plate-pin|add-plate-clamp|remove|auto-avoid|wizard`, `setup pose|part-pose|arrange-parts|align-parts|pattern|clear-patterns|nest-sheet`, and `transform-model --setup`) exclusively through one-shot `ProjectSession::execute_with_context` sessions.
  - Fixes CLI `workholding add-rotary` chuck dimension synchronization onto `Setup.rotary`, unified `RemoveFixture` dangling-ref / `FixtureDatumPin` WCS cleanup and transitive carryover dirtying, pre-mutation fixture-plate slot/bounds validation, `clear-patterns` also clearing `Setup.sheet_nest`, and oversized zero-fit sheet rejection while keeping `cli_docs_parity` and `cli_skill_parity` green and `size_of::<Cli>() <= 64`.
- **Zero-Slack Encapsulation Ratchet:** Drops `chip-cli` escape hatches from `42 -> 18` (`0` `legacy_doc_mut` / `0` `legacy_doc_and_history_mut` / `1` `&mut ProjectDocument` / `17` `let mut proj`), with `0` direct sites remaining in `commands/workholding*.rs` and `commands/setup/*.rs`.

---

## Project Properties, Tool Library, Machine Swap, & 2D Sketch CLI Command Parity (`p57-m3`, `p57-m5`)

- **Zero Direct Sites in `commands/tools/*.rs`, `commands/sketch/*.rs`, `commands/import_2d.rs` (append), & `commands/project.rs` (mutations):**
  - Routes `project set-properties|swap-machine|apply-presets`, `tools add|edit|remove|prune|sync|import-fusion|preset add|edit|remove` (project scope), `import-2d` (append mode), and `sketch create|add-entity|edit-entity|move-entity|remove-entity|remove|transform|rebuild|import-2d` exclusively through one-shot `ProjectSession::execute_with_context` sessions—eliminating all `6` counted D7/D6 CLI sites plus all `14` hidden `ToolStore::Project` and `let mut doc` sketch sites.
  - Fixes CLI `display_units` parametric sketch expression re-evaluation, `tools remove --force` Rest/carryover dirtying, `sketch rebuild` (all-sketches mode) dependent-op dirtying, collision-free sketch/entity IDs after deletion, and emits additive `invalidated_setup_ids` / `invalidated_op_ids` fields in `--json` payloads while keeping `cli_docs_parity` and `cli_skill_parity` green and `size_of::<Cli>() <= 64`.
- **Zero-Slack Encapsulation Ratchet:** Drops `chip-cli` escape hatches from `18 -> 12` (`0` `legacy_doc_mut` / `0` `legacy_doc_and_history_mut` / **`0` `&mut ProjectDocument`** / `12` `let mut proj`).

---

## Front-End Encapsulation Lockout: Model, Reload, Persistence, & Filtered Generation (`p58-m3`, `p58-m5`)

- **Zero Direct Sites Across `chip-cli` (`0 / 0 / 0 / 0`):**
  - Migrates `project new|save|add-model|remove-model`, `transform-model` (project-level), `reload-step`, `import-2d --new-project`, `import-mesh`, `generate`, `validate`, `simulate`, and `build` onto `ProjectSession` (`ProjectSession::{create_new, save_to_path}`, D8 `AddModel`/`RemoveModel`/`TransformModel`/`ReloadModelCad`, and D9 `GenerationScope` / `generate_blocking_with_parts_filtered`).
  - `project save --output <dest>` delegates directly to `ProjectSession::save_to_path`, normalizing model paths, 2D sketch `source_asset` paths, and custom font paths relative to the destination directory while preserving `builtin://sample/...` URIs and deterministic sorted tool tables.
  - `generate --op <id>` / `--setup <sel>` runs strictly through read-only `GenerationScope` (never mutating `op.suppressed`, retiring the final `NON_LIFECYCLE_ALLOWLIST` entry in `command_encapsulation_guard.rs`) and reports exact `executed_op_ids` (target + upstream Rest dependencies) in `GenerateReportJson` while preserving `size_of::<Cli>() <= 64`, `cli_docs_parity`, and `cli_skill_parity`.

---

## Phase 60 Command Completeness, Canonical Report DTOs, & Machine Setup Library Commands (`p60-m2`–`p60-m5`)

- **All `18` Missing CLI Commands Added (`size_of::<Cli>() <= 64 B`, `size_of::<Commands>() <= 32 B`):** Closes every remaining CLI command parity gap across workholding (`edit`, `duplicate`, `reorder`, `set-auto-avoid`, `remove --hardware-id`, `edit-pin`, `edit-plate-clamp`), operations (`tabs`, `materialize-preset`, `bottom-height`), keep-outs (`promote`, `detach`), sketches (`update`, `duplicate`, `reorder`, `duplicate-entity`, `reorder-entity`), and project models (`update-model`), synchronized with `docs/cli-reference.{md,html}` (`cli_docs_parity`) and `skills/chipcutter-cli/` (`cli_skill_parity`).
- **Canonical Report DTOs & Defaults:** Emits canonical `chip_project::reports::{GenerateReportJson, ClExportBundle, BuildSummaryJson, AdvisorFixReportJson, VerifyGcodeReportJson, ProjectSimReportJson}` JSON payloads matching Standalone MCP and Embedded GUI MCP, derives fixture defaults from `FixtureBody::default_*` (`ImportedModel` clearance `1.0 mm`), standardizes `Auto` simulation backend default across `simulate`/`build`/`verify-gcode`, and aligns `advisor fix --op` to explicit `--all` for non-critical fixes.
- **Machine Setup / Global Library Commands & Non-Destructive Drift Reporting:** Routes global Tool Library (`ToolStore::Global`), custom Machine Definitions (`commands/machines.rs`), and custom Post Profiles (`commands/posts.rs`) through typed library command sessions (`ToolLibrarySession`, `MachineLibrarySession`, `PostProfileSession`), and reports load-time project-vs-library drift non-destructively during inspection/validation without silently mutating loaded `.chip.toml` files.

---

## Phase 64 Portable Profile & Tool Library References, Transitive `.chipz` Archiving, & Mutually Exclusive CLI Flags (`p64-m1`, `p64-m7`)

1. **Zero-Ambiguity TOML Serialization & Transitive `.chipz` Bundling (`chip-tools`, `chip-machines`, `chip-project`):**
   - Keeps `.chip.toml` `schema_version = 3` and all `21 / 21` golden G-code tests 100% backward compatible by adding optional mutually exclusive external-file keys alongside preset-ID keys (`machine_id` vs. `machine_file`, `post_profile` vs. `post_profile_file`, `default_post_profile` vs. `default_post_profile_file`, `default_post_profile_4axis` vs. `default_post_profile_4axis_file`), plus optional portable `ProjectDocument::tools_file` (`skip_serializing_if = "Option::is_none"`, preserving embedded `ProjectDocument::tools` snapshots losslessly).
   - Preset-ID keys reject path-like tokens (`/`, `\`, `..`, `.machine.toml`, `.post.toml`); external file keys require `.machine.toml` / `.post.toml` / `.tools.toml` suffixes and enforce path-traversal containment; specifying both paired machine or post keys fails immediately with `AmbiguousMachineReference` / `AmbiguousPostReference`.
   - `ProjectSession::save_to_path` (`normalize_project_paths_for_save`) re-relativizes linked external profile and `tools_file` paths cleanly across directories, and `pack_chipz_bundle_with_options` transitively packs linked `.machine.toml`, `.post.toml`, and `.tools.toml` graphs (`machines/<name>.machine.toml`, `posts/<name>.post.toml`, `tools/<name>.tools.toml`) with zip-slip `BundleError::UnsafeEntryPath` protection; `PresetStore` honors `Explicit File > ProjectOrBundle > UserConfig > BuiltIn` without ever shadowing compiled-in built-ins.
2. **Mutually Exclusive CLI Flags, Machine Preamble Controls, & Portable Tool Library Parity (`chip-cli`, `docs/cli-reference.{md,html}`, `skills/chipcutter-cli/`):**
   - Enforces mutual exclusion via `clap` `conflicts_with` across `project new|set-properties|swap-machine`, `setup add|set-post`, `build`, `validate`, `advisor`, `verify-gcode`, `machines inspect|edit`, and `posts inspect|edit`: `--machine <id>` vs. `--machine-file <path>`, `--post <id>` vs. `--post-file <path>`, `--default-post <id>` vs. `--default-post-file <path>`, `--default-post-4axis <id>` vs. `--default-post-4axis-file <path>`, and `--id <id>` vs. `--file <path>` (plus `--save-file <path>`).
   - Adds machine preamble/postamble override flags (`--preamble-line`, `--postamble-line`, `--clear-preamble`, `--clear-postamble`, `--gcode-conflict-policy keep|overwrite`) on `chipcutter machines edit`, emits optional `tools_file` in `chipcutter project info --json`, and resolves `resolve_project_tools` in `chipcutter tools list` (tagging `"project"` vs. `"tools_file"` origins) while preserving `size_of::<Cli>() <= 64 B`, `size_of::<Commands>() <= 32 B`, `cli_docs_parity` (`3/3`), and `cli_skill_parity` (`4/4`).
