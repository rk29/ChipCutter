# ChipCutter CLI Reference (`chipcutter`)

> **Auto-Generated Reference (`v0.64.0`)** — Introspected directly from `Cli::command()` via `cargo run --locked -p chip-cli --example generate_cli_docs`. Do not hand-edit this file; edit `clap` doc comments or `crates/chip-cli/src/docgen/` and regenerate.
> **Interactive Searchable Version:** [https://rk29.github.io/ChipCutter/cli-reference.html](https://rk29.github.io/ChipCutter/cli-reference.html) · **Guided Walkthrough:** [Tutorial 33: Scriptable Headless CLI Project Authoring](tutorials/33-scriptable-cli-project-authoring.md)

ChipCutter headless CAM CLI (project/setup/sketch/op/keepout authoring, STEP inspection, measurement, reach, advisor, generation, validation, simulation, G-code build, & profile libraries)

| Metric | Count |
|---|---|
| Binary | `chipcutter` (`v0.64.0`) |
| Top-Level Commands | 26 |
| Total Commands & Subcommands | 155 (143 executable leaves) |
| Documented Arguments & Flags | 1429 |

## Quick Reference

- [Global Usage & Options](#global-usage--options)
- [Command Directory](#command-directory)
- [Exit Codes](#exit-codes)
- [Environment Variables](#environment-variables)
- [JSON Output Contract (`--json`)](#json-output-contract---json)
- [End-to-End Composable Workflow Recipes](#end-to-end-composable-workflow-recipes)

## Global Usage & Options

```bash
chipcutter <COMMAND> [OPTIONS]
chipcutter --help
chipcutter --version
```

| Flag | Description |
|---|---|
| `-h`, `--help` | Print command usage, flags, and subcommands (available on every command and subcommand). |
| `-V`, `--version` | Print the `chipcutter` semantic version (`0.64.0`). |

## Command Directory

### Authoring (6 top-level · 101 total)

Scriptable project, setup, WCS, oriented stock, parametric 2D sketch, CAM operation, keep-out, and 3D workholding authoring.

- [`chipcutter project`](#cmd-project) — Project lifecycle, metadata, machine swap, and model authoring (`new`, `info`, `set-properties`, `swap-machine`, `add-model`, `list-models`, `edit-model`, `remove-model`, `save`)
  - [`chipcutter project new`](#cmd-project-new) — Create a new `.chip.toml` project (3D or Pure-2D sheet) with optional machine & material defaults
  - [`chipcutter project info`](#cmd-project-info) — Inspect normalized project metadata (schema version, models, sketches, keep-outs, tools, setups, machine, material)
  - [`chipcutter project set-properties`](#cmd-project-set-properties) — Edit project-level properties (name, units, machine, workpiece material) and optionally auto-match presets
  - [`chipcutter project swap-machine`](#cmd-project-swap-machine) — Preview or atomically apply a machine switch with compatible tool replacement & optional unused-tool pruning
  - [`chipcutter project add-model`](#cmd-project-add-model) — Attach a 3D STEP/STL/OBJ/3MF model (`part` or `fixture` role) to an existing project
  - [`chipcutter project list-models`](#cmd-project-list-models) — List all 3D models (`part` and `fixture`) in a project with transforms and per-body STEP summaries
  - [`chipcutter project edit-model`](#cmd-project-edit-model) — Edit a 3D model entry's semantic role (`part`/`fixture`) and/or mesh unit override
  - [`chipcutter project remove-model`](#cmd-project-remove-model) — Remove a 3D model entry by ID from a project
  - [`chipcutter project save`](#cmd-project-save) — Re-serialize a project deterministically and migrate v1/v2 schemas losslessly to schema v3
- [`chipcutter setup`](#cmd-setup) — Clamping Setup authoring (`list`, `inspect`, `list-parts`, `add`, `duplicate`, `remove`, `reorder`, `set-stock`, `set-wcs`, `set-model-pose`, `set-part-pose`, `set-rotary`, `set-post`, `set-target-bodies`)
  - [`chipcutter setup list`](#cmd-setup-list) — List all Setups configured in a project
  - [`chipcutter setup inspect`](#cmd-setup-inspect) — Inspect resolved WCS origin/axes, raw stock AABB, target part AABB, fixtures, and rotary envelope
  - [`chipcutter setup list-parts`](#cmd-setup-list-parts) — List all part models / STEP solid bodies participating in a Setup with inclusion flags, transforms, and posed bounds
  - [`chipcutter setup add`](#cmd-setup-add) — Add a new clamping Setup to a project
  - [`chipcutter setup duplicate`](#cmd-setup-duplicate) — Duplicate an existing Setup immediately after it with a unique ID and dirty cloned operations
  - [`chipcutter setup remove`](#cmd-setup-remove) — Remove a Setup from a project (updating any carryover references)
  - [`chipcutter setup reorder`](#cmd-setup-reorder) — Reorder a Setup to a target 0-based index (propagating carryover dirty invalidation)
  - [`chipcutter setup rename`](#cmd-setup-rename) — Rename an existing Setup without dirtying clean operations
  - [`chipcutter setup set-stock`](#cmd-setup-set-stock) — Configure stock geometry (`relative-box`, `fixed-box`, `relative-cylinder`, `fixed-cylinder`) and carryover
  - [`chipcutter setup set-wcs`](#cmd-setup-set-wcs) — Configure Setup WCS orientation, origin anchor, offsets, axis flips, and Z clocking
  - [`chipcutter setup set-model-pose`](#cmd-setup-set-model-pose) — Orient and position the 3D CAD model independently for a single Setup (rigid SE(3) pose)
  - [`chipcutter setup set-part-pose`](#cmd-setup-set-part-pose) — Configure per-part or per-STEP-body inclusion and rigid SE(3) placement inside a Setup
  - [`chipcutter setup arrange-parts`](#cmd-setup-arrange-parts) — Arrange included parts in a Setup along a linear +X row or a 2D XY grid with Z grounding
  - [`chipcutter setup align-parts`](#cmd-setup-align-parts) — Align selected parts in a Setup to a shared bottom, top, or center reference plane
  - [`chipcutter setup pattern-parts`](#cmd-setup-pattern-parts) — Create, update, or clear parametric rectangular, polar, or mirror part patterns in a Setup
  - [`chipcutter setup nest-sheet`](#cmd-setup-nest-sheet) — Nest requested 3D part models and quantities onto a fixed 2D sheet with clearance, margin, and grain rules
  - [`chipcutter setup set-rotary`](#cmd-setup-set-rotary) — Configure 4th-axis rotary kinematics (drive mode, axis, chuck dimensions, clearance, unwind)
  - [`chipcutter setup set-post`](#cmd-setup-set-post) — Set a Setup's target post-processor profile ID
  - [`chipcutter setup set-target-bodies`](#cmd-setup-set-target-bodies) — Set explicit target CAD body IDs for a Setup (`all`/`clear` resets to all part bodies)
- [`chipcutter sketch`](#cmd-sketch) — 2D Sketch Layer authoring & feature extraction (`list`, `inspect`, `create`, `edit`, `duplicate`, `remove`, `reorder`, `add-rect`, `add-circle`, `add-slot`, `add-polygon`, `add-polyline`, `add-bolt-circle`, `add-text`, `move-entity`, `set-construction`, `remove-entity`, `duplicate-entity`, `rebuild`, `extract-features`, `transform`, `import-2d`)
  - [`chipcutter sketch list`](#cmd-sketch-list) — List all 2D Sketch Layers in a project
  - [`chipcutter sketch inspect`](#cmd-sketch-inspect) — Inspect evaluated regions, islands, open chains, entities, 3D plane, hole centers, and optional pair distances of a Sketch Layer
  - [`chipcutter sketch create`](#cmd-sketch-create) — Create a new 2D Sketch Layer anchored to Setup XY or a 3D planar B-Rep face
  - [`chipcutter sketch edit`](#cmd-sketch-edit) — Edit a Sketch Layer's display name, visibility, default cut depth, or plane/face anchor
  - [`chipcutter sketch duplicate`](#cmd-sketch-duplicate) — Duplicate a 2D Sketch Layer directly below the original with a unique ID
  - [`chipcutter sketch remove`](#cmd-sketch-remove) — Remove a 2D Sketch Layer from the project
  - [`chipcutter sketch reorder`](#cmd-sketch-reorder) — Reorder a 2D Sketch Layer to a destination 0-based index in the project's sketch list
  - [`chipcutter sketch add-rect`](#cmd-sketch-add-rect) — Add a parametric Rectangle entity to a Sketch Layer
  - [`chipcutter sketch add-circle`](#cmd-sketch-add-circle) — Add a parametric Circle entity to a Sketch Layer
  - [`chipcutter sketch add-slot`](#cmd-sketch-add-slot) — Add a parametric Stadium Slot entity to a Sketch Layer
  - [`chipcutter sketch add-polygon`](#cmd-sketch-add-polygon) — Add a parametric Regular Polygon entity to a Sketch Layer
  - [`chipcutter sketch add-polyline`](#cmd-sketch-add-polyline) — Add a 2D Polyline entity (from `--points` or `--polyline-json`) to a Sketch Layer
  - [`chipcutter sketch add-bolt-circle`](#cmd-sketch-add-bolt-circle) — Add a parametric Bolt Circle hole pattern entity to a Sketch Layer
  - [`chipcutter sketch add-text`](#cmd-sketch-add-text) — Add a CAM Typography Text entity (TrueType outline or single-line Hershey engraving font)
  - [`chipcutter sketch move-entity`](#cmd-sketch-move-entity) — Move a sketch entity in XY (`--dx`/`--dy` or `--to-x`/`--to-y`) and/or reorder its list slot (`--to-slot`)
  - [`chipcutter sketch set-construction`](#cmd-sketch-set-construction) — Toggle whether a sketch entity is reference-only construction geometry
  - [`chipcutter sketch remove-entity`](#cmd-sketch-remove-entity) — Remove an entity from a Sketch Layer
  - [`chipcutter sketch duplicate-entity`](#cmd-sketch-duplicate-entity) — Duplicate an entity directly beneath it inside a Sketch Layer
  - [`chipcutter sketch rebuild`](#cmd-sketch-rebuild) — Re-evaluate parametric expressions and rebuild planar regions across one or all sketches
  - [`chipcutter sketch extract-features`](#cmd-sketch-extract-features) — Extract 2.5D CAM features from a sketch against a Setup (validating spindle-axis alignment)
  - [`chipcutter sketch transform`](#cmd-sketch-transform) — Scale, fit, rotate, translate, or center an entire Sketch Layer as a 2D group
  - [`chipcutter sketch import-2d`](#cmd-sketch-import-2d) — Import a 2D DXF or SVG drawing into a Sketch Layer with optional group scale/fit/center/rotate
- [`chipcutter op`](#cmd-op) — CAM operation authoring & toolpath inspection (`list`, `inspect`, `inspect-toolpath`, `add`, `edit`, `select`, `set-tabs`, `materialize-preset`, `suppress`, `unsuppress`, `duplicate`, `remove`, `reorder`)
  - [`chipcutter op list`](#cmd-op-list) — List operations in a project (optionally filtered to one Setup)
  - [`chipcutter op inspect`](#cmd-op-inspect) — Inspect full operation details, selections, heights, passes, and strategy parameters
  - [`chipcutter op inspect-toolpath`](#cmd-op-inspect-toolpath) — Inspect generated toolpath geometry, Z-levels, stepover/cusp, entry modes, kinematics, and optional clearances
  - [`chipcutter op add`](#cmd-op-add) — Add a new CAM operation of any of the 18 strategies (plus `adaptive-2d`) to a Setup
  - [`chipcutter op edit`](#cmd-op-edit) — Edit an existing operation's tool, preset, heights, passes, strategy params, rest, or feed-opt (propagating Rest DAG dirty flags)
  - [`chipcutter op select`](#cmd-op-select) — Bind 3D B-Rep faces/edges/holes or 2D sketch regions/entities/layers to an operation
  - [`chipcutter op suppress`](#cmd-op-suppress) — Suppress an operation so it is excluded from generation/simulation/posting
  - [`chipcutter op unsuppress`](#cmd-op-unsuppress) — Unsuppress a suppressed operation
  - [`chipcutter op duplicate`](#cmd-op-duplicate) — Duplicate an operation immediately below it (propagating Rest DAG dirty flags)
  - [`chipcutter op remove`](#cmd-op-remove) — Remove an operation from its Setup (propagating Rest DAG dirty flags)
  - [`chipcutter op reorder`](#cmd-op-reorder) — Reorder an operation to a destination 0-based index within its Setup (propagating Rest DAG dirty flags)
  - [`chipcutter op set-tabs`](#cmd-op-set-tabs) — Configure holding tabs (`enabled`, automatic/manual placement, and manual tab anchors) on a `contour-2d` operation
  - [`chipcutter op materialize-preset`](#cmd-op-materialize-preset) — Materialize a physics-derived cutting preset onto an operation's tool and clear manual feed overrides
- [`chipcutter keepout`](#cmd-keepout) — Shared Avoid / Keep-Out region authoring (`list`, `add`, `edit`, `remove`, `link`, `unlink`, `apply-to-setup`, `promote`, `detach`, `reorder`)
  - [`chipcutter keepout list`](#cmd-keepout-list) — List all reusable Shared Avoid / Keep-Out regions in a project
  - [`chipcutter keepout add`](#cmd-keepout-add) — Add a named Shared Avoid / Keep-Out region (from sketch, CAD face/edge/hole, fixture IDs, or a 3D box)
  - [`chipcutter keepout edit`](#cmd-keepout-edit) — Edit a Shared Avoid / Keep-Out region's name, clearances, geometry, or suppressed state
  - [`chipcutter keepout remove`](#cmd-keepout-remove) — Delete a Shared Avoid / Keep-Out region and prune references across all operations
  - [`chipcutter keepout link`](#cmd-keepout-link) — Link a Shared Avoid / Keep-Out region to an operation
  - [`chipcutter keepout unlink`](#cmd-keepout-unlink) — Unlink a Shared Avoid / Keep-Out region from an operation
  - [`chipcutter keepout apply-to-setup`](#cmd-keepout-apply-to-setup) — Apply a Shared Keep-Out region and/or `avoid_all_fixtures` across every operation in a Setup
  - [`chipcutter keepout promote`](#cmd-keepout-promote) — Promote an operation's local keep-out geometry/fixtures into a reusable Shared Keep-Out region and link it
  - [`chipcutter keepout detach`](#cmd-keepout-detach) — Copy a linked Shared Keep-Out region into an operation's local avoid list and unlink the shared region
  - [`chipcutter keepout reorder`](#cmd-keepout-reorder) — Reorder a Shared Keep-Out region to a destination 0-based index in the project list
- [`chipcutter workholding`](#cmd-workholding) — 3D workholding fixture & wizard utilities (`list`, `add-vise`, `add-vblock`, `add-parallels`, `add-block-123`, `add-clamp`, `add-spoilboard`, `add-plate`, `add-pin`, `edit-pin`, `add-plate-clamp`, `edit-plate-clamp`, `add-rotary`, `add-model`, `edit`, `duplicate`, `reorder`, `set-auto-avoid`, `remove`, `flip-jig`, `plate-flip-wizard`, `soft-jaws`)
  - [`chipcutter workholding list`](#cmd-workholding-list) — List all configured Setup fixtures, resolved WCS bounding boxes, margins, and triangle counts
  - [`chipcutter workholding add-vise`](#cmd-workholding-add-vise) — Add a parametric two-jaw machinist vise (generic or Inception Low Profile preset, with optional step shelves, body & parallels) to a Setup
  - [`chipcutter workholding add-vblock`](#cmd-workholding-add-vblock) — Add a parametric precision V-block cradle (with analytic round/square-diamond seating & optional overhead bridge clamp) to a Setup
  - [`chipcutter workholding add-parallels`](#cmd-workholding-add-parallels) — Add a matched pair of machinist parallels elevating stock with an open central through-cut channel to a Setup
  - [`chipcutter workholding add-block-123`](#cmd-workholding-add-block-123) — Add precision imperial (`1x2x3 in`) or metric (`25x50x75 mm`) 1-2-3 setup blocks in any face-up orientation to a Setup
  - [`chipcutter workholding add-clamp`](#cmd-workholding-add-clamp) — Add a parametric toe / strap clamp (with heel riser and T-slot stud tower) to a Setup
  - [`chipcutter workholding add-spoilboard`](#cmd-workholding-add-spoilboard) — Add a sacrificial MDF / tooling-plate spoilboard beneath a Setup's stock
  - [`chipcutter workholding add-plate`](#cmd-workholding-add-plate) — Add a parametric modular fixture plate (SMW metric/imperial/micro or custom grid) to a Setup
  - [`chipcutter workholding add-pin`](#cmd-workholding-add-pin) — Add a grid-snapped locating dowel pin to an existing modular fixture plate
  - [`chipcutter workholding edit-pin`](#cmd-workholding-edit-pin) — Edit an existing locating dowel pin on a modular fixture plate
  - [`chipcutter workholding add-plate-clamp`](#cmd-workholding-add-plate-clamp) — Add a grid-snapped low-profile bolt-down clamp to an existing modular fixture plate
  - [`chipcutter workholding edit-plate-clamp`](#cmd-workholding-edit-plate-clamp) — Edit an existing bolt-down clamp on a modular fixture plate
  - [`chipcutter workholding add-rotary`](#cmd-workholding-add-rotary) — Add a built-in 4th-axis rotary module fixture (headstock, 3-jaw/4-jaw chuck, optional tailstock & base plate) to a Setup
  - [`chipcutter workholding add-model`](#cmd-workholding-add-model) — Attach an imported 3D fixture model (STEP/STL/OBJ/3MF) to a Setup as an `ImportedModel` fixture
  - [`chipcutter workholding edit`](#cmd-workholding-edit) — Edit an existing Setup fixture's name, enabled state, clearance, pose, or archetype fields
  - [`chipcutter workholding duplicate`](#cmd-workholding-duplicate) — Duplicate an existing Setup fixture immediately below it with a collision-free ID and spatial offset
  - [`chipcutter workholding reorder`](#cmd-workholding-reorder) — Reorder a Setup fixture to a destination 0-based index
  - [`chipcutter workholding set-auto-avoid`](#cmd-workholding-set-auto-avoid) — Enable or disable automatic rapid-lift fixture avoidance on a Setup
  - [`chipcutter workholding remove`](#cmd-workholding-remove) — Remove a configured fixture (or a single pin/clamp via `--hardware-id`) from a Setup
  - [`chipcutter workholding flip-jig`](#cmd-workholding-flip-jig) — Generate symmetric two-sided dowel-pin registration holes, Op-1 pin drilling, spoilboard setup, and paired 180° Op-2 flip setup
  - [`chipcutter workholding plate-flip-wizard`](#cmd-workholding-plate-flip-wizard) — Run the Vise-to-Fixture-Plate Dowel Flip Wizard (Setup 0 vise dowel prep, Setup 1 plate + pins/clamps/probed WCS, and 180°-flipped Setup 2)
  - [`chipcutter workholding soft-jaws`](#cmd-workholding-soft-jaws) — Generate contoured CNC-machinable soft-jaw Setup and/or watertight 3D-printable `.stl` soft jaws

### Analysis & Import (7 top-level · 9 total)

CAD/mesh/vector inspection, exact f64 B-Rep metrology, cutter reach & min-radius analysis, cutting-physics advisor, and 3D/2D model import.

- [`chipcutter inspect`](#cmd-inspect) — Inspect a 3D STEP (`.step`/`.stp`), Triangle Mesh (`.stl`/`.obj`/`.3mf`), or 2D Vector (`.dxf`/`.svg`) file (`--topology`, `--expand`)
- [`chipcutter measure`](#cmd-measure) — Exact `f64` B-Rep/WCS measurement, Setup layout clearances (`--setup-clearances`), and simulated stock caliper (`--simulated-stock`)
- [`chipcutter reach`](#cmd-reach) — Analyze minimum internal corner radii, blocked slots/holes, and flute/stickout reach against a cutter
- [`chipcutter advisor`](#cmd-advisor) — Cutting-physics machinability advisor (`check`, `fix`)
  - [`chipcutter advisor check`](#cmd-advisor-check) — Evaluate cutting physics (spindle load, MRR, deflection, chip thinning, helical hazards)
  - [`chipcutter advisor fix`](#cmd-advisor-fix) — Apply recommended MachinabilityFix actions and write the updated `.chip.toml`
- [`chipcutter import-mesh`](#cmd-import-mesh) — Import a 3D triangle mesh (`.stl`, `.obj`, or `.3mf`) into a new `schema_version = 3` `.chip.toml` project
- [`chipcutter transform-model`](#cmd-transform-model) — Non-destructively rotate, scale, or translate the primary 3D model (STEP or STL/OBJ/3MF) in a `.chip.toml` project
- [`chipcutter import-2d`](#cmd-import-2d) — Import a 2D `.dxf` or `.svg` vector file into a new Pure-2D `.chip.toml` job (or append to `--project`)

### Pipeline (5 top-level · 5 total)

Parallel DAG toolpath generation, CL-data export, project & strict-physics validation, Heightmap/Tri-Dexel/Cylindrical 6-rule simulation, and verified G-code posting.

- [`chipcutter generate`](#cmd-generate) — Generate toolpaths in parallel and optionally emit structured CL-data JSON (`--emit-cl`)
- [`chipcutter validate`](#cmd-validate) — Validate a `.chip.toml` project's STEP hashes, tools, Setups, WCS, selections, Z heights, and machine limits
- [`chipcutter simulate`](#cmd-simulate) — Run headless CAM stock removal (Heightmap or Tri-Dexel) & 5-rule crash/gouge + error-volume verification
- [`chipcutter verify-gcode`](#cmd-verify-gcode) — Parse and verify standalone external G-code (`.nc`/`.ngc`/`.tap`/`.gcode`/`.cnc`) via Tri-Dexel volumetric stock simulation and 6-rule crash/gouge detection
- [`chipcutter build`](#cmd-build) — Generate toolpaths in parallel, verify zero critical crashes/gouges, and post-process G-code (`07-post-processor.md`)

### Libraries & Profiles (4 top-level · 34 total)

Unified global & project tool libraries, cutting-physics presets, Fusion 360 import, and read-only-protected machine & post-processor profiles.

- [`chipcutter tools`](#cmd-tools) — Tool library CRUD, cutting presets, calculator & Fusion 360 import (`list`, `inspect`, `add`, `edit`, `duplicate`, `remove`, `prune-unused`, `sync-from-machine`, `preset`, `import-fusion`, `calc`, `match-preset`, `materials`)
  - [`chipcutter tools list`](#cmd-tools-list) — List tools in a project, machine definition, or global user tool library
  - [`chipcutter tools inspect`](#cmd-tools-inspect) — Inspect full cutter geometry, stickout, and cutting presets for a tool
  - [`chipcutter tools add`](#cmd-tools-add) — Add a new cutting tool (any of the 11 cutter geometries) to a project or global tool library
  - [`chipcutter tools edit`](#cmd-tools-edit) — Edit an existing cutting tool's dimensions, stickout, spindle/coolant, or metadata
  - [`chipcutter tools duplicate`](#cmd-tools-duplicate) — Duplicate an existing cutting tool with a new ID and tool number
  - [`chipcutter tools remove`](#cmd-tools-remove) — Remove a cutting tool from a project (refuses in-use tools unless `--force`) or global library
  - [`chipcutter tools prune-unused`](#cmd-tools-prune-unused) — Prune all embedded project tools not referenced by any operation
  - [`chipcutter tools sync-from-machine`](#cmd-tools-sync-from-machine) — Sync tools from a machine definition (defaults to project's active machine) into a project
  - [`chipcutter tools preset`](#cmd-tools-preset) — Manage per-material cutting presets on a tool (`add`, `delete`)
    - [`chipcutter tools preset add`](#cmd-tools-preset-add) — Add (or replace) a per-material cutting preset on a tool
    - [`chipcutter tools preset delete`](#cmd-tools-preset-delete) — Delete a cutting preset by ID from a tool
  - [`chipcutter tools add-preset`](#cmd-tools-add-preset) — Add (or replace) a per-material cutting preset on a tool (shorthand for `tools preset add`)
  - [`chipcutter tools import-fusion`](#cmd-tools-import-fusion) — Convert a Fusion 360 `.json` or `.tools` (ZIP) library into a native `.tools.toml` file
  - [`chipcutter tools calc`](#cmd-tools-calc) — Coupled SFM/RPM/chipload/feed and radial chip-thinning calculator
  - [`chipcutter tools match-preset`](#cmd-tools-match-preset) — Match the best cutting preset on a tool for a workpiece material (with family fallback)
  - [`chipcutter tools materials`](#cmd-tools-materials) — List the curated built-in workpiece material physics catalog
- [`chipcutter machines`](#cmd-machines) — Machine definition utilities (`list`, `inspect`, `clone`, `edit`, `delete`, `export`, `import`)
  - [`chipcutter machines list`](#cmd-machines-list) — List all built-in (read-only) and custom user machine definitions
  - [`chipcutter machines inspect`](#cmd-machines-inspect) — Print full specifications and tool library for a machine ID or `.machine.toml` path
  - [`chipcutter machines clone`](#cmd-machines-clone) — Clone any built-in or custom machine (plus its tool set) into user configuration space
  - [`chipcutter machines edit`](#cmd-machines-edit) — Edit a custom user machine definition (built-in machines are strictly read-only)
  - [`chipcutter machines delete`](#cmd-machines-delete) — Delete a custom user machine definition (built-in machines are strictly read-only)
  - [`chipcutter machines export`](#cmd-machines-export) — Export any machine definition and its full tool set as a shareable `.machine.toml`
  - [`chipcutter machines import`](#cmd-machines-import) — Validate and import a shared `.machine.toml` into user configuration space
- [`chipcutter posts`](#cmd-posts) — Post-processor profile utilities (`list`, `inspect`, `clone`, `edit`, `delete`, `export`, `import`)
  - [`chipcutter posts list`](#cmd-posts-list) — List all built-in (read-only) and custom user post-processor profiles
  - [`chipcutter posts inspect`](#cmd-posts-inspect) — Inspect full dialect settings for a post profile ID or `.post.toml` file path
  - [`chipcutter posts clone`](#cmd-posts-clone) — Clone any built-in or custom post profile into mutable user configuration space
  - [`chipcutter posts edit`](#cmd-posts-edit) — Edit a custom user post-processor profile (built-in profiles are strictly read-only)
  - [`chipcutter posts delete`](#cmd-posts-delete) — Delete a custom user post-processor profile (built-in profiles are strictly read-only)
  - [`chipcutter posts export`](#cmd-posts-export) — Export any built-in or custom post profile to a shareable `.post.toml` file
  - [`chipcutter posts import`](#cmd-posts-import) — Validate and import a `.post.toml` file into user configuration space
- [`chipcutter list-posts`](#cmd-list-posts) — List all built-in and discovered custom post-processor profiles (backward-compatible alias for `posts list`)

### Automation (4 top-level · 6 total)

Associative STEP revision re-matching, portable .chipz archive packaging, deterministic test fixture generation, and headless MCP/CI automation.

- [`chipcutter generate-sample-step`](#cmd-generate-sample-step) — Write ChipCutter's programmatic machined sample STEP file (and optional `.chip.toml` job) to disk
- [`chipcutter reload-step`](#cmd-reload-step) — Reload an updated STEP model into a `.chip.toml` project and re-bind selections via `GeometricSignature`
- [`chipcutter bundle`](#cmd-bundle) — Portable `.chipz` archive utilities (`pack` / `unpack`, `09-persistence-cli.md` §2)
  - [`chipcutter bundle pack`](#cmd-bundle-pack) — Pack a `.chip.toml` project, its STEP models, and custom `.post.toml` files into a portable `.chipz` archive
  - [`chipcutter bundle unpack`](#cmd-bundle-unpack) — Unpack a `.chipz` bundle archive into a directory on disk
- [`chipcutter mcp`](#cmd-mcp) — Start ChipCutter's standalone headless Model Context Protocol (MCP) server over `stdio` or Streamable HTTP

## Exit Codes

| Code | Meaning | Details |
|---|---|---|
| `0` | **Success** | Command succeeded, validation passed (including strict-physics checks when enabled), simulation reported 0 critical crashes/gouges/fixture collisions, and all requested artifacts were written. |
| `1` | **Runtime, Validation, Physics, or Simulation Failure** | Returned on I/O or CAD/mesh parse errors, invalid Z-height or WCS configuration, Critical machinability findings under `validate --strict-physics` or `advisor check --strict`, 6-rule simulation crashes/gouges/fixture collisions, or unresolved associative STEP selections unless `--allow-needs-repick` is passed. |
| `2` | **CLI Usage / Argument Parsing Error** | Emitted by `clap` when an unknown subcommand, unrecognized flag, missing required argument, or invalid enum value is supplied. |

## Environment Variables

| Variable | Default Behavior | Details |
|---|---|---|
| `CHIPCUTTER_CONFIG_DIR` | OS user config directory (e.g. ~/.config/chipcutter on Linux) | Overrides the upgrade-safe user configuration root for custom `.machine.toml` profiles, `.post.toml` profiles, and `default.tools.toml` global custom tools. Export this in CI or batch scripts to isolate automation from personal shop libraries (explicit `--config-dir` flags take precedence where available). |
| `CHIPCUTTER_MCP_TOKEN` | Unset (optional on loopback; mandatory for non-loopback HTTP binds) | Bearer authentication token for `chipcutter mcp --transport http` when `--token` is omitted. Required whenever `--host` binds a non-loopback address such as `0.0.0.0`. |
| `WGPU_BACKEND` | Auto-selected by wgpu (Vulkan / DX12 / Metal / GL) | Selects the headless GPU compute backend when running `chipcutter simulate --backend gpu` or `--backend auto` (for example `WGPU_BACKEND=vulkan` with Mesa Lavapipe on headless Linux CI). |
| `RUST_LOG` | Minimal diagnostics on stderr | Standard `tracing` filter directive (e.g. `RUST_LOG=chip_cam=debug,chip_sim=info`) routing structured diagnostic logs to stderr without polluting `--json` stdout payloads. |

## Command Reference

---

### Category: Authoring

Scriptable project, setup, WCS, oriented stock, parametric 2D sketch, CAM operation, keep-out, and 3D workholding authoring.

<a id="cmd-project"></a>
#### `chipcutter project`

Project lifecycle, metadata, machine swap, and model authoring (`new`, `info`, `set-properties`, `swap-machine`, `add-model`, `list-models`, `edit-model`, `remove-model`, `save`)

```bash
chipcutter project <COMMAND>
```

| Subcommand | Summary |
|---|---|
| [`new`](#cmd-project-new) | Create a new `.chip.toml` project (3D or Pure-2D sheet) with optional machine & material defaults |
| [`info`](#cmd-project-info) | Inspect normalized project metadata (schema version, models, sketches, keep-outs, tools, setups, machine, material) |
| [`set-properties`](#cmd-project-set-properties) | Edit project-level properties (name, units, machine, workpiece material) and optionally auto-match presets |
| [`swap-machine`](#cmd-project-swap-machine) | Preview or atomically apply a machine switch with compatible tool replacement & optional unused-tool pruning |
| [`add-model`](#cmd-project-add-model) | Attach a 3D STEP/STL/OBJ/3MF model (`part` or `fixture` role) to an existing project |
| [`list-models`](#cmd-project-list-models) | List all 3D models (`part` and `fixture`) in a project with transforms and per-body STEP summaries |
| [`edit-model`](#cmd-project-edit-model) | Edit a 3D model entry's semantic role (`part`/`fixture`) and/or mesh unit override |
| [`remove-model`](#cmd-project-remove-model) | Remove a 3D model entry by ID from a project |
| [`save`](#cmd-project-save) | Re-serialize a project deterministically and migrate v1/v2 schemas losslessly to schema v3 |

<a id="cmd-project-new"></a>
##### `chipcutter project new`

Create a new `.chip.toml` project (3D or Pure-2D sheet) with optional machine & material defaults

```bash
chipcutter project new [OPTIONS] <OUTPUT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<OUTPUT>` | required | — | Destination `.chip.toml` file path |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--name <NAME>` | value | — | Project display name (defaults to output file stem) |
| `--units <UNITS>` | value | Default: `mm` | Display units (`mm` or `in`) |
| `--machine <MACHINE>` | value | — | Optional target CNC machine preset ID (embeds machine tools & applies post defaults; mutually exclusive with `--machine-file`) |
| `--machine-file <MACHINE_FILE>` | value | — | Optional explicit external `.machine.toml` file path (mutually exclusive with `--machine`) |
| `--config-dir <CONFIG_DIR>` | value | — | Optional user configuration root directory for custom machine lookup |
| `--material <MATERIAL>` | value | — | Optional workpiece material ID (e.g. `aluminum-6061-t6`, `brass-c360`, `mild-steel-1018`) |
| `--pure-2d` | flag | — | Initialize a Pure-2D sheet job (`models = []`) |
| `--stock-x <STOCK_X>` | value | — | Explicit stock width along X (`mm`, creates FixedBox stock when combined with `--stock-y`) |
| `--stock-y <STOCK_Y>` | value | — | Explicit stock depth along Y (`mm`, creates FixedBox stock when combined with `--stock-x`) |
| `--stock-z <STOCK_Z>` | value | — | Explicit stock/sheet thickness along Z (`mm`, default `12.0` for `--pure-2d`) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-project-info"></a>
##### `chipcutter project info`

Inspect normalized project metadata (schema version, models, sketches, keep-outs, tools, setups, machine, material)

```bash
chipcutter project info [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file or `.chipz` bundle |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--json` | flag | — | Emit structured JSON summary to stdout |

<a id="cmd-project-set-properties"></a>
##### `chipcutter project set-properties`

Edit project-level properties (name, units, machine, workpiece material) and optionally auto-match presets

```bash
chipcutter project set-properties [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--name <NAME>` | value | — | Update project display name |
| `--units <UNITS>` | value | — | Update display units (`mm` or `in`) |
| `--machine <MACHINE>` | value | — | Associate project with a CNC machine preset ID (mutually exclusive with `--machine-file`) |
| `--machine-file <MACHINE_FILE>` | value | — | Associate project with an external `.machine.toml` file path (mutually exclusive with `--machine`) |
| `--sync-setups` | flag | — | Also sync setup post-processor profiles & rotary chuck defaults when `--machine` is provided |
| `--config-dir <CONFIG_DIR>` | value | — | Optional user configuration root directory for custom machine lookup |
| `--material <MATERIAL>` | value | — | Set project workpiece material ID (or custom material name) |
| `--apply-presets` | flag | — | Auto-match cutting presets across existing operations for the project material (preserving manual overrides) |
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-project-swap-machine"></a>
##### `chipcutter project swap-machine`

Preview or atomically apply a machine switch with compatible tool replacement & optional unused-tool pruning

```bash
chipcutter project swap-machine [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--machine <MACHINE>` | value | — | Target CNC machine preset ID (mutually exclusive with `--machine-file`) |
| `--machine-file <MACHINE_FILE>` | value | — | Target external `.machine.toml` file path (mutually exclusive with `--machine`) |
| `--config-dir <CONFIG_DIR>` | value | — | Optional user configuration root directory for custom machine lookup |
| `--no-sync-setups` | flag | — | Skip syncing setup post-processor profiles and rotary chuck defaults |
| `--prune-unused` | flag | — | Prune embedded project tools that are no longer referenced by any operation |
| `--dry-run` | flag | — | Preview the tool swap plan without modifying or saving the project |
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-project-add-model"></a>
##### `chipcutter project add-model`

Attach a 3D STEP/STL/OBJ/3MF model (`part` or `fixture` role) to an existing project

```bash
chipcutter project add-model [OPTIONS] <PROJECT> <MODEL>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |
| `<MODEL>` | required | — | Path to 3D CAD (`.step`/`.stp`) or mesh (`.stl`/`.obj`/`.3mf`) model file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--id <ID>` | value | — | Optional explicit model ID (defaults to `model_<n>` or `fixture_model_<n>`) |
| `--role <ROLE>` | value | Default: `part` | Semantic model role (`part` or `fixture`) |
| `--mesh-units <MESH_UNITS>` | value | Default: `auto` | Optional explicit unit override for mesh imports (`auto`, `mm`, `in`, `cm`, `m`, `ft`, `um`) |
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-project-list-models"></a>
##### `chipcutter project list-models`

List all 3D models (`part` and `fixture`) in a project with transforms and per-body STEP summaries

```bash
chipcutter project list-models [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file or `.chipz` bundle |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-project-edit-model"></a>
##### `chipcutter project edit-model`

Edit a 3D model entry's semantic role (`part`/`fixture`) and/or mesh unit override

```bash
chipcutter project edit-model [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--id <ID>` | required, value | — | Target model ID or 0-based index |
| `--role <ROLE>` | value | — | Optional updated semantic model role (`part` or `fixture`) |
| `--mesh-units <MESH_UNITS>` | value | — | Optional updated mesh unit override (`auto`/`none` clears override; `mm`, `in`, `cm`, `m`, `ft`, `um`) |
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-project-remove-model"></a>
##### `chipcutter project remove-model`

Remove a 3D model entry by ID from a project

```bash
chipcutter project remove-model [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--id <ID>` | required, value | — | Model ID to remove |
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-project-save"></a>
##### `chipcutter project save`

Re-serialize a project deterministically and migrate v1/v2 schemas losslessly to schema v3

```bash
chipcutter project save [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Input `.chip.toml` project file or `.chipz` bundle |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-setup"></a>
#### `chipcutter setup`

Clamping Setup authoring (`list`, `inspect`, `list-parts`, `add`, `duplicate`, `remove`, `reorder`, `set-stock`, `set-wcs`, `set-model-pose`, `set-part-pose`, `set-rotary`, `set-post`, `set-target-bodies`)

```bash
chipcutter setup <COMMAND>
```

| Subcommand | Summary |
|---|---|
| [`list`](#cmd-setup-list) | List all Setups configured in a project |
| [`inspect`](#cmd-setup-inspect) | Inspect resolved WCS origin/axes, raw stock AABB, target part AABB, fixtures, and rotary envelope |
| [`list-parts`](#cmd-setup-list-parts) | List all part models / STEP solid bodies participating in a Setup with inclusion flags, transforms, and posed bounds |
| [`add`](#cmd-setup-add) | Add a new clamping Setup to a project |
| [`duplicate`](#cmd-setup-duplicate) | Duplicate an existing Setup immediately after it with a unique ID and dirty cloned operations |
| [`remove`](#cmd-setup-remove) | Remove a Setup from a project (updating any carryover references) |
| [`reorder`](#cmd-setup-reorder) | Reorder a Setup to a target 0-based index (propagating carryover dirty invalidation) |
| [`rename`](#cmd-setup-rename) | Rename an existing Setup without dirtying clean operations |
| [`set-stock`](#cmd-setup-set-stock) | Configure stock geometry (`relative-box`, `fixed-box`, `relative-cylinder`, `fixed-cylinder`) and carryover |
| [`set-wcs`](#cmd-setup-set-wcs) | Configure Setup WCS orientation, origin anchor, offsets, axis flips, and Z clocking |
| [`set-model-pose`](#cmd-setup-set-model-pose) | Orient and position the 3D CAD model independently for a single Setup (rigid SE(3) pose) |
| [`set-part-pose`](#cmd-setup-set-part-pose) | Configure per-part or per-STEP-body inclusion and rigid SE(3) placement inside a Setup |
| [`arrange-parts`](#cmd-setup-arrange-parts) | Arrange included parts in a Setup along a linear +X row or a 2D XY grid with Z grounding |
| [`align-parts`](#cmd-setup-align-parts) | Align selected parts in a Setup to a shared bottom, top, or center reference plane |
| [`pattern-parts`](#cmd-setup-pattern-parts) | Create, update, or clear parametric rectangular, polar, or mirror part patterns in a Setup |
| [`nest-sheet`](#cmd-setup-nest-sheet) | Nest requested 3D part models and quantities onto a fixed 2D sheet with clearance, margin, and grain rules |
| [`set-rotary`](#cmd-setup-set-rotary) | Configure 4th-axis rotary kinematics (drive mode, axis, chuck dimensions, clearance, unwind) |
| [`set-post`](#cmd-setup-set-post) | Set a Setup's target post-processor profile ID |
| [`set-target-bodies`](#cmd-setup-set-target-bodies) | Set explicit target CAD body IDs for a Setup (`all`/`clear` resets to all part bodies) |

<a id="cmd-setup-list"></a>
##### `chipcutter setup list`

List all Setups configured in a project

```bash
chipcutter setup list [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file or `.chipz` bundle |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-setup-inspect"></a>
##### `chipcutter setup inspect`

Inspect resolved WCS origin/axes, raw stock AABB, target part AABB, fixtures, and rotary envelope

```bash
chipcutter setup inspect [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file or `.chipz` bundle |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--setup <SETUP>` | value | — | Target Setup (0-based index, ID, or name; defaults to Setup 0) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-setup-list-parts"></a>
##### `chipcutter setup list-parts`

List all part models / STEP solid bodies participating in a Setup with inclusion flags, transforms, and posed bounds

```bash
chipcutter setup list-parts [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file or `.chipz` bundle |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--setup <SETUP>` | value | — | Target Setup (0-based index, ID, or name; defaults to Setup 0) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-setup-add"></a>
##### `chipcutter setup add`

Add a new clamping Setup to a project

```bash
chipcutter setup add [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--name <NAME>` | value | — | Optional explicit Setup display name |
| `--id <ID>` | value | — | Optional explicit unique Setup ID |
| `--wcs-slot <WCS_SLOT>` | value | — | Optional work offset slot (`g54`..`g59`) |
| `--post <POST>` | value | — | Optional post-processor preset ID override (mutually exclusive with `--post-file`) |
| `--post-file <POST_FILE>` | value | — | Optional explicit relative external `.post.toml` file path (mutually exclusive with `--post`) |
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-setup-duplicate"></a>
##### `chipcutter setup duplicate`

Duplicate an existing Setup immediately after it with a unique ID and dirty cloned operations

```bash
chipcutter setup duplicate [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--setup <SETUP>` | value | — | Source Setup (0-based index, ID, or name; defaults to Setup 0) |
| `--name <NAME>` | value | — | Optional custom name for the duplicated Setup |
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-setup-remove"></a>
##### `chipcutter setup remove`

Remove a Setup from a project (updating any carryover references)

```bash
chipcutter setup remove [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--setup <SETUP>` | required, value | — | Target Setup to remove (0-based index, ID, or name) |
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-setup-reorder"></a>
##### `chipcutter setup reorder`

Reorder a Setup to a target 0-based index (propagating carryover dirty invalidation)

```bash
chipcutter setup reorder [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--setup <SETUP>` | required, value | — | Target Setup to move (0-based index, ID, or name) |
| `--to <TO>` | required, value | — | Destination 0-based index (`0..setups.len()`) |
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-setup-rename"></a>
##### `chipcutter setup rename`

Rename an existing Setup without dirtying clean operations

```bash
chipcutter setup rename [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--setup <SETUP>` | required, value | — | Target Setup to rename (0-based index, ID, or name) |
| `--name <NAME>` | required, value | — | New non-empty display name for the Setup |
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-setup-set-stock"></a>
##### `chipcutter setup set-stock`

Configure stock geometry (`relative-box`, `fixed-box`, `relative-cylinder`, `fixed-cylinder`) and carryover

```bash
chipcutter setup set-stock [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--setup <SETUP>` | value | — | Target Setup (0-based index, ID, or name; defaults to Setup 0) |
| `--mode <MODE>` | value | — | Stock geometry mode (`relative-box`, `fixed-box`, `relative-cylinder`, `fixed-cylinder`) |
| `--side-x <SIDE_X>` | value | — | RelativeBox `+X` (and symmetric `-X`) side allowance (`mm` or expression) |
| `--side-neg-x <SIDE_NEG_X>` | value | — | RelativeBox `-X` side allowance (disables `symmetric_xy`) |
| `--side-y <SIDE_Y>` | value | — | RelativeBox `+Y` (and symmetric `-Y`) side allowance (`mm` or expression) |
| `--side-neg-y <SIDE_NEG_Y>` | value | — | RelativeBox `-Y` side allowance (disables `symmetric_xy`) |
| `--top-offset <TOP_OFFSET>` | value | — | RelativeBox / RelativeCylinder top Z/axial allowance (`mm` or expression) |
| `--bottom-offset <BOTTOM_OFFSET>` | value | — | RelativeBox / RelativeCylinder bottom Z/axial allowance (`mm` or expression) |
| `--sheet-thickness <SHEET_THICKNESS>` | value | — | RelativeBox Pure-2D nominal sheet thickness Z (`mm` or expression) |
| `--round-increment <ROUND_INCREMENT>` | value | — | RelativeBox round-up stock dimension increment (`mm`; `0` disables rounding) |
| `--x <X>` | value | — | FixedBox width along X (`mm` or expression) |
| `--y <Y>` | value | — | FixedBox depth along Y (`mm` or expression) |
| `--z <Z>` | value | — | FixedBox height along Z (`mm` or expression) |
| `--xy-align <XY_ALIGN>` | value | — | FixedBox XY alignment (`center` or `front-left`) |
| `--xy-dx <XY_DX>` | value | — | FixedBox `front-left` X offset (`mm` or expression) |
| `--xy-dy <XY_DY>` | value | — | FixedBox `front-left` Y offset (`mm` or expression) |
| `--z-align <Z_ALIGN>` | value | — | FixedBox Z alignment (`top`, `bottom`, or `center`) |
| `--z-allowance <Z_ALLOWANCE>` | value | — | FixedBox Z allowance for `top` or `bottom` alignment (`mm` or expression) |
| `--axis <AXIS>` | value | — | Cylindrical stock axis (`x`, `y`, or `z`) |
| `--radial-offset <RADIAL_OFFSET>` | value | — | RelativeCylinder radial allowance (`mm` or expression) |
| `--diameter <DIAMETER>` | value | — | FixedCylinder outer diameter (`mm` or expression) |
| `--length <LENGTH>` | value | — | FixedCylinder axial length (`mm` or expression) |
| `--axial-top-offset <AXIAL_TOP_OFFSET>` | value | — | FixedCylinder axial top allowance (`mm` or expression) |
| `--carryover-from <CARRYOVER_FROM>` | value | — | Carry over machined stock from an upstream Setup ID (pass `none` to clear) |
| `--rot-x <ROT_X>` | value | — | Set stock X Euler rotation angle (`deg`) about nominal stock center in Setup WCS |
| `--rot-y <ROT_Y>` | value | — | Set stock Y Euler rotation angle (`deg`) about nominal stock center in Setup WCS |
| `--rot-z <ROT_Z>` | value | — | Set stock Z Euler rotation angle (`deg`) about nominal stock center in Setup WCS |
| `--rot-axis <ROT_AXIS>` | value | — | Arbitrary 3D stock rotation axis `x,y,z` in Setup WCS (used together with `--rot-angle`) |
| `--rot-angle <ROT_ANGLE>` | value | — | Rotation angle in degrees around `--rot-axis` |
| `--move-x <MOVE_X>` | value | — | Set stock X translation (`mm`) in Setup WCS |
| `--move-y <MOVE_Y>` | value | — | Set stock Y translation (`mm`) in Setup WCS |
| `--move-z <MOVE_Z>` | value | — | Set stock Z translation (`mm`) in Setup WCS |
| `--reset-transform` | flag | — | Reset `Setup.stock_transform` to identity before applying any other transform flags |
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-setup-set-wcs"></a>
##### `chipcutter setup set-wcs`

Configure Setup WCS orientation, origin anchor, offsets, axis flips, and Z clocking

```bash
chipcutter setup set-wcs [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--setup <SETUP>` | value | — | Target Setup (0-based index, ID, or name; defaults to Setup 0) |
| `--origin <ORIGIN>` | value | — | WCS origin mode (`stock-box-point`, `model-box-point`, `selected-feature`, `fixture-pin`) |
| `--anchor <ANCHOR>` | value | — | 27-point box anchor (e.g. `top-front-left`, `top-center`, `bottom-front-left`, `volumetric-center`, or `min,min,max`) |
| `--feature <FEATURE>` | value | — | Selected CAD feature origin (`edge-start:N`, `edge-mid:N`, `edge-end:N`, `circle-center:N`, `hole-top:N`, `hole-bottom:N`) |
| `--fixture <FIXTURE>` | value | — | Fixture plate ID, name, or 0-based index (used with `--origin fixture-pin`) |
| `--pin <PIN>` | value | — | Dowel pin ID, name, or 0-based index on `--fixture` (used with `--origin fixture-pin`) |
| `--z-datum <Z_DATUM>` | value | — | Z zero elevation datum for `--origin fixture-pin` (`stock-top`, `plate-top`, `pin-top`, `stock-bottom`) |
| `--emit-probe-macro <EMIT_PROBE_MACRO>` | value | Values: `true`, `false`<br>Arity: `0..=1` | Emit opt-in G-code probing macro header for the active reference datum pin (`true`/`false`) |
| `--align <ALIGN>` | value | — | WCS orientation alignment mode (`model`, `selected-face-edge`, `select-z-x`, `select-xy-plane`) |
| `--z-face <Z_FACE>` | value | — | Face ID defining WCS `+Z` normal (used with `selected-face-edge`, `select-z-x`, or `select-xy-plane`) |
| `--z-edge <Z_EDGE>` | value | — | Edge ID defining WCS `+Z` direction (used with `select-z-x`) |
| `--x-face <X_FACE>` | value | — | Face ID defining WCS `+X` axis hint (used with `select-z-x`) |
| `--x-edge <X_EDGE>` | value | — | Edge ID defining WCS `+X` axis hint (used with `selected-face-edge`, `select-z-x`, or `select-xy-plane`) |
| `--offset <OFFSET>` | value | — | Additional signed WCS origin offset `x,y,z` (`mm` or expressions) |
| `--flip-z <FLIP_Z>` | value | Values: `true`, `false`<br>Arity: `0..=1` | Flip WCS Z axis 180° (`--flip-z` or `--flip-z false`) |
| `--flip-x <FLIP_X>` | value | Values: `true`, `false`<br>Arity: `0..=1` | Flip WCS X axis 180° (`--flip-x` or `--flip-x false`) |
| `--clock-90 <CLOCK_90>` | value | — | Quarter-turn Z clocking steps (`0`, `1`, `2`, `3`) |
| `--clock-deg <CLOCK_DEG>` | value | — | Arbitrary Z-axis rotation clocking in degrees (`extra_z_rot_deg`) |
| `--slot <SLOT>` | value | — | Optional work offset slot update (`g54`..`g59`) |
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-setup-set-model-pose"></a>
##### `chipcutter setup set-model-pose`

Orient and position the 3D CAD model independently for a single Setup (rigid SE(3) pose)

```bash
chipcutter setup set-model-pose [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--setup <SETUP>` | value | — | Target Setup (0-based index, ID, or name; defaults to Setup 0) |
| `--rot-x <ROT_X>` | value | — | Set X Euler rotation angle (`deg`) |
| `--rot-y <ROT_Y>` | value | — | Set Y Euler rotation angle (`deg`) |
| `--rot-z <ROT_Z>` | value | — | Set Z Euler rotation angle (`deg`) |
| `--rot-axis <ROT_AXIS>` | value | — | Arbitrary 3D rotation axis `x,y,z` (used together with `--rot-angle`) |
| `--rot-angle <ROT_ANGLE>` | value | — | Rotation angle in degrees around `--rot-axis` |
| `--move-x <MOVE_X>` | value | — | Set X translation (`mm`) |
| `--move-y <MOVE_Y>` | value | — | Set Y translation (`mm`) |
| `--move-z <MOVE_Z>` | value | — | Set Z translation (`mm`) |
| `--y-up-to-z-up` | flag | — | Apply `+90° X` (`Y-Up -> Z-Up`) world rotation around posed model center |
| `--center-xy` | flag | — | Center posed XY bounds on `(0, 0)` |
| `--drop-z0` | flag | — | Drop posed bottom (`min Z`) to `Z = 0` |
| `--align-top-z0` | flag | — | Align posed top (`max Z`) to `Z = 0` |
| `--reset` | flag | — | Reset per-Setup model pose to identity before applying any other flags |
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-setup-set-part-pose"></a>
##### `chipcutter setup set-part-pose`

Configure per-part or per-STEP-body inclusion and rigid SE(3) placement inside a Setup

```bash
chipcutter setup set-part-pose [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--part <PART>` | required, value | — | Target part selector `<model_id>[:<body_index>][#<instance_id>]` (e.g. `model_2`, `model_1:1`, or `model_1#rect_1_r0_c1`) |
| `--setup <SETUP>` | value | — | Target Setup (0-based index, ID, or name; defaults to Setup 0) |
| `--include` | flag | — | Include this part/body in the Setup's stock and machining |
| `--exclude` | flag | — | Exclude this part/body from the Setup's stock and machining |
| `--translate <TRANSLATE>` | value | — | Set XYZ translation `X,Y,Z` (`mm`) in Setup space |
| `--rotate <ROTATE>` | value | — | Set Euler XYZ rotation `RX,RY,RZ` (`deg`) in Setup space |
| `--rot-x <ROT_X>` | value | — | Set X Euler rotation angle (`deg`) |
| `--rot-y <ROT_Y>` | value | — | Set Y Euler rotation angle (`deg`) |
| `--rot-z <ROT_Z>` | value | — | Set Z Euler rotation angle (`deg`) |
| `--rot-axis <ROT_AXIS>` | value | — | Arbitrary 3D rotation axis `x,y,z` in posed world space (used with `--rot-angle`) |
| `--rot-angle <ROT_ANGLE>` | value | — | Rotation angle in degrees around `--rot-axis` |
| `--move-x <MOVE_X>` | value | — | Set X translation (`mm`) |
| `--move-y <MOVE_Y>` | value | — | Set Y translation (`mm`) |
| `--move-z <MOVE_Z>` | value | — | Set Z translation (`mm`) |
| `--y-up-to-z-up` | flag | — | Apply `+90° X` (`Y-Up -> Z-Up`) world rotation around the part's posed center |
| `--lay-flat-face <LAY_FLAT_FACE>` | value | — | Rotate the part so the specified planar B-Rep face ID rests flat pointing toward `-Z` |
| `--center-xy` | flag | — | Center the part's posed XY bounds on `(0, 0)` |
| `--drop-z0` | flag | — | Drop the part's posed bottom (`min Z`) to `Z = 0` |
| `--align-top-z0` | flag | — | Align the part's posed top (`max Z`) to `Z = 0` |
| `--mirror-x <MIRROR_X>` | value | Values: `true`, `false`<br>Arity: `0..=1` | Mirror this part across its local X axis (YZ plane; `--mirror-x` or `--mirror-x false`) |
| `--mirror-y <MIRROR_Y>` | value | Values: `true`, `false`<br>Arity: `0..=1` | Mirror this part across its local Y axis (XZ plane; `--mirror-y` or `--mirror-y false`) |
| `--reset` | flag | — | Reset this part's rigid pose (and mirror flags) to identity before applying other flags |
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-setup-arrange-parts"></a>
##### `chipcutter setup arrange-parts`

Arrange included parts in a Setup along a linear +X row or a 2D XY grid with Z grounding

```bash
chipcutter setup arrange-parts [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--setup <SETUP>` | value | — | Target Setup (0-based index, ID, or name; defaults to Setup 0) |
| `--mode <MODE>` | value | Default: `linear-x` | Arrangement layout mode (`linear-x`, `linear-y`, or `grid-xy`) |
| `--gap <GAP>` | value | Default: `5` | Spacing gap between adjacent parts in millimeters (must be >= 0.0) |
| `--max-row-width <MAX_ROW_WIDTH>` | value | — | Maximum row width in millimeters before wrapping to the next +Y row (`grid-xy` mode) |
| `--ground-z <GROUND_Z>` | value | Default: `zero` | Z-grounding target (`zero`, `stock-bottom`, or numeric Z height in mm) |
| `--parts <PARTS>` | repeatable | — | Optional subset of part selectors (`<model_id>` or `<model_id>:<body_index>`) |
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-setup-align-parts"></a>
##### `chipcutter setup align-parts`

Align selected parts in a Setup to a shared bottom, top, or center reference plane

```bash
chipcutter setup align-parts [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--setup <SETUP>` | value | — | Target Setup (0-based index, ID, or name; defaults to Setup 0) |
| `--align <ALIGN>` | required, value | — | Alignment mode (`bottoms`, `tops`, `center-x`, or `center-y`) |
| `--reference <REFERENCE>` | value | — | Optional reference part selector (`<model_id>` or `<model_id>:<body_index>`; defaults to first target part) |
| `--parts <PARTS>` | repeatable | — | Optional subset of part selectors (`<model_id>` or `<model_id>:<body_index>`); aligns all included parts when omitted |
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-setup-pattern-parts"></a>
##### `chipcutter setup pattern-parts`

Create, update, or clear parametric rectangular, polar, or mirror part patterns in a Setup

```bash
chipcutter setup pattern-parts [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--setup <SETUP>` | value | — | Target Setup (0-based index, ID, or name; defaults to Setup 0) |
| `--mode <MODE>` | value | — | Pattern mode (`rect`, `polar`, `mirror`, or `clear`) |
| `--source-part <SOURCE_PART>` | value | — | Source part selector `<model_id>[:<body_index>][#<instance_id>]` (defaults to primary part) |
| `--pattern-id <PATTERN_ID>` | value | — | Stable pattern ID used to update or clear an existing pattern (auto-generated when omitted) |
| `--count-x <COUNT_X>` | value | — | Rectangular array column count along +X (`rect` mode) |
| `--count-y <COUNT_Y>` | value | — | Rectangular array row count along +Y (`rect` mode) |
| `--spacing-x <SPACING_X>` | value | — | Rectangular array X center-to-center spacing in mm (`rect` mode) |
| `--spacing-y <SPACING_Y>` | value | — | Rectangular array Y center-to-center spacing in mm (`rect` mode) |
| `--alternating-mirror-x` | flag | — | Alternate mirror-X on odd columns (`rect` mode) |
| `--count <COUNT>` | value | — | Polar array total instance count (`polar` mode) |
| `--center <CENTER>` | value | — | Polar array center `x,y` in mm (`polar` mode; default `0,0`) |
| `--radius <RADIUS>` | value | — | Polar array orbit radius in mm (`polar` mode; `0` orbits at current radial offset) |
| `--start-angle <START_ANGLE>` | value | — | Polar array start angle in degrees (`polar` mode; default `0.0`) |
| `--sweep-deg <SWEEP_DEG>` | value | — | Polar array angular span in degrees (`polar` mode; default `360.0`) |
| `--step-angle <STEP_ANGLE>` | value | — | Polar array angular step per instance in degrees (alternative to `--sweep-deg`) |
| `--rotate-instances <ROTATE_INSTANCES>` | value | Values: `true`, `false`<br>Arity: `0..=1` | Rotate each polar instance around +Z as it orbits (`polar` mode; default `true`) |
| `--mirror-plane <MIRROR_PLANE>` | value | — | Mirror symmetry plane (`yz`/`x` reflects across x = offset; `xz`/`y` reflects across y = offset) |
| `--offset <OFFSET>` | value | — | Mirror symmetry plane coordinate offset in mm (`mirror` mode; default `0.0`) |
| `--keep-original <KEEP_ORIGINAL>` | value | Values: `true`, `false`<br>Arity: `0..=1` | Keep source part included alongside mirrored copy (`mirror` mode; default `true`) |
| `--clear` | flag | — | Remove derived instances for `--pattern-id` (or all patterns when `--pattern-id` is omitted) |
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-setup-nest-sheet"></a>
##### `chipcutter setup nest-sheet`

Nest requested 3D part models and quantities onto a fixed 2D sheet with clearance, margin, and grain rules

```bash
chipcutter setup nest-sheet [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--setup <SETUP>` | value | — | Target Setup (0-based index, ID, or name; defaults to Setup 0) |
| `--sheet-width <SHEET_WIDTH>` | required, value | — | Target sheet width along +X in millimeters (must be > 0) |
| `--sheet-height <SHEET_HEIGHT>` | required, value | — | Target sheet height along +Y in millimeters (must be > 0) |
| `--margin <MARGIN>` | value | Default: `5` | Perimeter sheet border margin in millimeters (must be >= 0; default `5.0`) |
| `--part-spacing <PART_SPACING>` | value | — | Explicit inter-part spacing in millimeters (defaults to `6.0` when `--tool-diameter` is omitted) |
| `--tool-diameter <TOOL_DIAMETER>` | value | — | Optional cutting tool diameter in millimeters enforcing minimum inter-part clearance |
| `--grain <GRAIN>` | value | Default: `locked` | Grain-direction Z-rotation policy (`locked`, `parallel`, `orthogonal`, or `free`) |
| `--angle-step <ANGLE_STEP>` | value | — | Angular step increment in degrees when `--grain free` is active (`(0, 180]`, default `15.0`) |
| `--allow-mirror` | flag | — | Allow local X-mirroring of asymmetric parts during nesting |
| `--qty <QTY>` | repeatable | — | Per-part requested quantity `<PART_SELECTOR>=<N>` (repeatable; defaults to 1 per included part) |
| `--sync-stock` | flag | — | Synchronize Setup stock to a `FixedBox` matching the configured nesting sheet dimensions |
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-setup-set-rotary"></a>
##### `chipcutter setup set-rotary`

Configure 4th-axis rotary kinematics (drive mode, axis, chuck dimensions, clearance, unwind)

```bash
chipcutter setup set-rotary [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--setup <SETUP>` | value | — | Target Setup (0-based index, ID, or name; defaults to Setup 0) |
| `--mode <MODE>` | value | — | Rotary drive mode (`disabled`, `2-linear`, `indexed`, `simultaneous`) |
| `--axis <AXIS>` | value | — | Rotary axis (`a`/`x`, `b`/`y`, `c`/`z`) |
| `--direction <DIRECTION>` | value | — | Positive angular rotation polarity (`ccw`/`right-hand` or `cw`/`left-hand`) |
| `--axis-letter <AXIS_LETTER>` | value | — | Explicit G-code rotary axis letter override (`A`, `B`, `C`, or `auto` to clear) |
| `--center-offset <CENTER_OFFSET>` | value | — | Centerline perpendicular WCS offset `a,b` (`mm` or expressions) |
| `--chuck-diameter <CHUCK_DIAMETER>` | value | — | Rotary chuck outer diameter (`mm` or expression) |
| `--chuck-length <CHUCK_LENGTH>` | value | — | Rotary chuck jaw axial length (`mm` or expression) |
| `--chuck-side <CHUCK_SIDE>` | value | — | Which stock end holds the rotary chuck (`negative`/`-` or `positive`/`+`) |
| `--clearance-radius <CLEARANCE_RADIUS>` | value | — | Extra radial clearance outside stock outer radius for safe indexing (`mm` or expression) |
| `--unwind <UNWIND>` | value | — | Angular unwind policy (`continuous`, `shortest`, `positive`) |
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-setup-set-post"></a>
##### `chipcutter setup set-post`

Set a Setup's target post-processor profile ID

```bash
chipcutter setup set-post [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--setup <SETUP>` | value | — | Target Setup (0-based index, ID, or name; defaults to Setup 0) |
| `--post <POST>` | value | — | Target post-processor preset ID (e.g. `grbl`, `linuxcnc`, `carvera`; mutually exclusive with `--post-file`) |
| `--post-file <POST_FILE>` | value | — | Target external relative `.post.toml` file path (mutually exclusive with `--post`) |
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-setup-set-target-bodies"></a>
##### `chipcutter setup set-target-bodies`

Set explicit target CAD body IDs for a Setup (`all`/`clear` resets to all part bodies)

```bash
chipcutter setup set-target-bodies [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--setup <SETUP>` | value | — | Target Setup (0-based index, ID, or name; defaults to Setup 0) |
| `--bodies <BODIES>` | required, value | — | Comma-separated target body IDs (e.g. `0,1`), or `all`/`clear` to target all part bodies |
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-sketch"></a>
#### `chipcutter sketch`

2D Sketch Layer authoring & feature extraction (`list`, `inspect`, `create`, `edit`, `duplicate`, `remove`, `reorder`, `add-rect`, `add-circle`, `add-slot`, `add-polygon`, `add-polyline`, `add-bolt-circle`, `add-text`, `move-entity`, `set-construction`, `remove-entity`, `duplicate-entity`, `rebuild`, `extract-features`, `transform`, `import-2d`)

```bash
chipcutter sketch <COMMAND>
```

| Subcommand | Summary |
|---|---|
| [`list`](#cmd-sketch-list) | List all 2D Sketch Layers in a project |
| [`inspect`](#cmd-sketch-inspect) | Inspect evaluated regions, islands, open chains, entities, 3D plane, hole centers, and optional pair distances of a Sketch Layer |
| [`create`](#cmd-sketch-create) | Create a new 2D Sketch Layer anchored to Setup XY or a 3D planar B-Rep face |
| [`edit`](#cmd-sketch-edit) | Edit a Sketch Layer's display name, visibility, default cut depth, or plane/face anchor |
| [`duplicate`](#cmd-sketch-duplicate) | Duplicate a 2D Sketch Layer directly below the original with a unique ID |
| [`remove`](#cmd-sketch-remove) | Remove a 2D Sketch Layer from the project |
| [`reorder`](#cmd-sketch-reorder) | Reorder a 2D Sketch Layer to a destination 0-based index in the project's sketch list |
| [`add-rect`](#cmd-sketch-add-rect) | Add a parametric Rectangle entity to a Sketch Layer |
| [`add-circle`](#cmd-sketch-add-circle) | Add a parametric Circle entity to a Sketch Layer |
| [`add-slot`](#cmd-sketch-add-slot) | Add a parametric Stadium Slot entity to a Sketch Layer |
| [`add-polygon`](#cmd-sketch-add-polygon) | Add a parametric Regular Polygon entity to a Sketch Layer |
| [`add-polyline`](#cmd-sketch-add-polyline) | Add a 2D Polyline entity (from `--points` or `--polyline-json`) to a Sketch Layer |
| [`add-bolt-circle`](#cmd-sketch-add-bolt-circle) | Add a parametric Bolt Circle hole pattern entity to a Sketch Layer |
| [`add-text`](#cmd-sketch-add-text) | Add a CAM Typography Text entity (TrueType outline or single-line Hershey engraving font) |
| [`move-entity`](#cmd-sketch-move-entity) | Move a sketch entity in XY (`--dx`/`--dy` or `--to-x`/`--to-y`) and/or reorder its list slot (`--to-slot`) |
| [`set-construction`](#cmd-sketch-set-construction) | Toggle whether a sketch entity is reference-only construction geometry |
| [`remove-entity`](#cmd-sketch-remove-entity) | Remove an entity from a Sketch Layer |
| [`duplicate-entity`](#cmd-sketch-duplicate-entity) | Duplicate an entity directly beneath it inside a Sketch Layer |
| [`rebuild`](#cmd-sketch-rebuild) | Re-evaluate parametric expressions and rebuild planar regions across one or all sketches |
| [`extract-features`](#cmd-sketch-extract-features) | Extract 2.5D CAM features from a sketch against a Setup (validating spindle-axis alignment) |
| [`transform`](#cmd-sketch-transform) | Scale, fit, rotate, translate, or center an entire Sketch Layer as a 2D group |
| [`import-2d`](#cmd-sketch-import-2d) | Import a 2D DXF or SVG drawing into a Sketch Layer with optional group scale/fit/center/rotate |

<a id="cmd-sketch-list"></a>
##### `chipcutter sketch list`

List all 2D Sketch Layers in a project

```bash
chipcutter sketch list [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file or `.chipz` bundle |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-sketch-inspect"></a>
##### `chipcutter sketch inspect`

Inspect evaluated regions, islands, open chains, entities, 3D plane, hole centers, and optional pair distances of a Sketch Layer

```bash
chipcutter sketch inspect [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file or `.chipz` bundle |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--sketch <SKETCH>` | required, value | — | Target Sketch (ID, name, or 0-based index) |
| `--setup <SETUP>` | value | — | Optional Setup filter (ID, name, or 0-based index) for resolving the sketch's 3D WCS plane |
| `--measure-pair <MEASURE_PAIR>` | value | — | Optional comma-separated entity pair `<a,b>` (entity index, ID, or name) for exact 2D center/edge distance measurement |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-sketch-create"></a>
##### `chipcutter sketch create`

Create a new 2D Sketch Layer anchored to Setup XY or a 3D planar B-Rep face

```bash
chipcutter sketch create [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--name <NAME>` | required, value | — | Display name for the new sketch layer |
| `--id <ID>` | value | — | Optional explicit unique Sketch ID |
| `--setup <SETUP>` | required, value | — | Associated Setup (ID, name, or 0-based index) |
| `--anchor <ANCHOR>` | value | Default: `setup-xy` | Sketch coordinate frame anchor (`setup-xy` or `planar-face`) |
| `--plane-ref <PLANE_REF>` | value | Default: `stock-top` | Setup XY reference Z plane (`stock-top`, `model-top`, `stock-bottom`, `wcs-origin`) |
| `--face <FACE>` | value | — | 3D planar face ID (required when `--anchor planar-face`) |
| `--origin-mode <ORIGIN_MODE>` | value | Default: `face-centroid` | Origin placement for planar-face sketches (`face-centroid` or `setup-wcs-projected`) |
| `--clock-deg <CLOCK_DEG>` | value | Default: `0` | In-plane X-axis clocking angle in degrees (for `planar-face`) |
| `--z-offset <Z_OFFSET>` | value | Default: `0` | Signed Z offset from the anchor plane (`mm` or expression) |
| `--cut-depth <CUT_DEPTH>` | value | Default: `6.0` | Default cut depth associated with this sketch (`mm` or expression) |
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-sketch-edit"></a>
##### `chipcutter sketch edit`

Edit a Sketch Layer's display name, visibility, default cut depth, or plane/face anchor

```bash
chipcutter sketch edit [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--sketch <SKETCH>` | required, value | — | Target Sketch (ID, name, or 0-based index) |
| `--name <NAME>` | value | — | Updated display name for the sketch layer |
| `--visible <VISIBLE>` | value | Values: `true`, `false` | Show or hide the sketch layer (`true` or `false`) |
| `--cut-depth <CUT_DEPTH>` | value | — | Updated default cut depth (`mm` or expression) |
| `--anchor <ANCHOR>` | value | — | Updated sketch anchor mode (`setup-xy` or `planar-face`) |
| `--setup <SETUP>` | value | — | Updated associated Setup (ID, name, or 0-based index) |
| `--plane-ref <PLANE_REF>` | value | — | Updated Setup XY reference Z plane (`stock-top`, `model-top`, `stock-bottom`, `wcs-origin`) |
| `--face <FACE>` | value | — | Updated 3D planar face ID (when rebinding to `planar-face`) |
| `--origin-mode <ORIGIN_MODE>` | value | — | Updated origin placement for planar-face sketches (`face-centroid` or `setup-wcs-projected`) |
| `--clock-deg <CLOCK_DEG>` | value | — | Updated in-plane X-axis clocking angle in degrees (for `planar-face`) |
| `--z-offset <Z_OFFSET>` | value | — | Updated signed Z offset from the anchor plane (`mm` or expression) |
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-sketch-duplicate"></a>
##### `chipcutter sketch duplicate`

Duplicate a 2D Sketch Layer directly below the original with a unique ID

```bash
chipcutter sketch duplicate [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--sketch <SKETCH>` | required, value | — | Source Sketch (ID, name, or 0-based index) |
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-sketch-remove"></a>
##### `chipcutter sketch remove`

Remove a 2D Sketch Layer from the project

```bash
chipcutter sketch remove [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--sketch <SKETCH>` | required, value | — | Target Sketch (ID, name, or 0-based index) |
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-sketch-reorder"></a>
##### `chipcutter sketch reorder`

Reorder a 2D Sketch Layer to a destination 0-based index in the project's sketch list

```bash
chipcutter sketch reorder [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--sketch <SKETCH>` | required, value | — | Target Sketch (ID, name, or 0-based index) |
| `--to <TO>` | required, value | — | Destination 0-based index within the project's sketch list |
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-sketch-add-rect"></a>
##### `chipcutter sketch add-rect`

Add a parametric Rectangle entity to a Sketch Layer

```bash
chipcutter sketch add-rect [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--sketch <SKETCH>` | required, value | — | Target Sketch (ID, name, or 0-based index) |
| `--id <ID>` | value | — | Optional entity ID |
| `--name <NAME>` | value | — | Optional entity display name |
| `--sub-layer <SUB_LAYER>` | value | — | Optional sub-layer name |
| `--anchor <ANCHOR>` | value | Default: `center` | Rectangle anchor (`center` or `front-left`) |
| `--x <X>` | value | Default: `0` | Anchor X coordinate (`mm` or expression) |
| `--y <Y>` | value | Default: `0` | Anchor Y coordinate (`mm` or expression) |
| `--width <WIDTH>` | required, value | — | Width along X (`mm` or expression) |
| `--height <HEIGHT>` | required, value | — | Height along Y (`mm` or expression) |
| `--corner-radius <CORNER_RADIUS>` | value | Default: `0` | Corner fillet radius (`mm` or expression) |
| `--rotation <ROTATION>` | value | Default: `0` | Rotation angle in degrees |
| `--construction` | flag | — | Mark entity as construction geometry (excluded from regions/toolpaths) |
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-sketch-add-circle"></a>
##### `chipcutter sketch add-circle`

Add a parametric Circle entity to a Sketch Layer

```bash
chipcutter sketch add-circle [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--sketch <SKETCH>` | required, value | — | Target Sketch (ID, name, or 0-based index) |
| `--id <ID>` | value | — | Optional entity ID |
| `--name <NAME>` | value | — | Optional entity display name |
| `--sub-layer <SUB_LAYER>` | value | — | Optional sub-layer name |
| `--x <X>` | value | Default: `0` | Center X coordinate (`mm` or expression) |
| `--y <Y>` | value | Default: `0` | Center Y coordinate (`mm` or expression) |
| `--diameter <DIAMETER>` | required, value | — | Circle diameter (`mm` or expression) |
| `--construction` | flag | — | Mark entity as construction geometry |
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-sketch-add-slot"></a>
##### `chipcutter sketch add-slot`

Add a parametric Stadium Slot entity to a Sketch Layer

```bash
chipcutter sketch add-slot [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--sketch <SKETCH>` | required, value | — | Target Sketch (ID, name, or 0-based index) |
| `--id <ID>` | value | — | Optional entity ID |
| `--name <NAME>` | value | — | Optional entity display name |
| `--sub-layer <SUB_LAYER>` | value | — | Optional sub-layer name |
| `--mode <MODE>` | value | Default: `center-to-center` | Length convention (`center-to-center` or `overall-length`) |
| `--x <X>` | value | Default: `0` | Center X coordinate (`mm` or expression) |
| `--y <Y>` | value | Default: `0` | Center Y coordinate (`mm` or expression) |
| `--length <LENGTH>` | required, value | — | Slot length (`mm` or expression) |
| `--width <WIDTH>` | required, value | — | Slot width (`mm` or expression) |
| `--angle <ANGLE>` | value | Default: `0` | Slot orientation angle in degrees |
| `--construction` | flag | — | Mark entity as construction geometry |
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-sketch-add-polygon"></a>
##### `chipcutter sketch add-polygon`

Add a parametric Regular Polygon entity to a Sketch Layer

```bash
chipcutter sketch add-polygon [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--sketch <SKETCH>` | required, value | — | Target Sketch (ID, name, or 0-based index) |
| `--id <ID>` | value | — | Optional entity ID |
| `--name <NAME>` | value | — | Optional entity display name |
| `--sub-layer <SUB_LAYER>` | value | — | Optional sub-layer name |
| `--x <X>` | value | Default: `0` | Center X coordinate (`mm` or expression) |
| `--y <Y>` | value | Default: `0` | Center Y coordinate (`mm` or expression) |
| `--sides <SIDES>` | value | Default: `6` | Number of polygon sides (`>= 3`) |
| `--sizing <SIZING>` | value | Default: `across-flats` | Sizing convention (`across-flats`, `circumscribed`, `inscribed`) |
| `--diameter <DIAMETER>` | required, value | — | Polygon diameter / across-flats width (`mm` or expression) |
| `--corner-radius <CORNER_RADIUS>` | value | Default: `0` | Optional corner fillet radius (`mm` or expression) |
| `--rotation <ROTATION>` | value | Default: `0` | Rotation angle in degrees |
| `--construction` | flag | — | Mark entity as construction geometry |
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-sketch-add-polyline"></a>
##### `chipcutter sketch add-polyline`

Add a 2D Polyline entity (from `--points` or `--polyline-json`) to a Sketch Layer

```bash
chipcutter sketch add-polyline [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--sketch <SKETCH>` | required, value | — | Target Sketch (ID, name, or 0-based index) |
| `--id <ID>` | value | — | Optional entity ID |
| `--name <NAME>` | value | — | Optional entity display name |
| `--sub-layer <SUB_LAYER>` | value | — | Optional sub-layer name |
| `--points <POINTS>` | value | — | Semicolon-separated `x,y` vertex pairs (e.g. `0,0;50,0;50,30;0,30`) |
| `--polyline-json <POLYLINE_JSON>` | value | — | Optional full `ArcPolyline2D` JSON payload (inline or `@file.json`) |
| `--closed` | flag | — | Close the polyline back to its first vertex (used with `--points`) |
| `--translate-x <TRANSLATE_X>` | value | Default: `0` | Additional X translation (`mm` or expression) |
| `--translate-y <TRANSLATE_Y>` | value | Default: `0` | Additional Y translation (`mm` or expression) |
| `--scale <SCALE>` | value | Default: `1` | Uniform scale factor |
| `--rotation <ROTATION>` | value | Default: `0` | Rotation angle in degrees |
| `--construction` | flag | — | Mark entity as construction geometry |
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-sketch-add-bolt-circle"></a>
##### `chipcutter sketch add-bolt-circle`

Add a parametric Bolt Circle hole pattern entity to a Sketch Layer

```bash
chipcutter sketch add-bolt-circle [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--sketch <SKETCH>` | required, value | — | Target Sketch (ID, name, or 0-based index) |
| `--id <ID>` | value | — | Optional entity ID |
| `--name <NAME>` | value | — | Optional entity display name |
| `--sub-layer <SUB_LAYER>` | value | — | Optional sub-layer name |
| `--x <X>` | value | Default: `0` | Center X coordinate (`mm` or expression) |
| `--y <Y>` | value | Default: `0` | Center Y coordinate (`mm` or expression) |
| `--bcd <BCD>` | required, value | — | Bolt circle pitch diameter (`mm` or expression) |
| `--hole-diameter <HOLE_DIAMETER>` | required, value | — | Individual hole diameter (`mm` or expression) |
| `--count <COUNT>` | value | Default: `6` | Number of evenly spaced holes (`1..=360`) |
| `--start-angle <START_ANGLE>` | value | Default: `0` | Starting angle of the first hole in degrees |
| `--construction` | flag | — | Mark entity as construction geometry |
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-sketch-add-text"></a>
##### `chipcutter sketch add-text`

Add a CAM Typography Text entity (TrueType outline or single-line Hershey engraving font)

```bash
chipcutter sketch add-text [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--sketch <SKETCH>` | required, value | — | Target Sketch (ID, name, or 0-based index) |
| `--id <ID>` | value | — | Optional entity ID |
| `--name <NAME>` | value | — | Optional entity display name |
| `--sub-layer <SUB_LAYER>` | value | — | Optional sub-layer name |
| `--text <TEXT>` | required, value | — | Text string to engrave / pocket / V-carve |
| `--font <FONT>` | value | Default: `outline` | Font source (`outline`, `hershey`, `hershey-simplex`, `hershey-duplex`, `hershey-mono`, `hershey-script`, or `@path/to/font.ttf`) |
| `--height <HEIGHT>` | value | Default: `12.0` | Capital letter height (`mm` or expression) |
| `--x <X>` | value | Default: `0` | Anchor X coordinate (`mm` or expression) |
| `--y <Y>` | value | Default: `0` | Anchor Y coordinate (`mm` or expression) |
| `--h-align <H_ALIGN>` | value | Default: `center` | Horizontal alignment (`left`, `center`, `right`) |
| `--v-align <V_ALIGN>` | value | Default: `middle` | Vertical alignment (`baseline`, `middle`, `top`) |
| `--spacing <SPACING>` | value | Default: `0` | Extra letter spacing (`mm` or expression; negative welds overlapping glyphs) |
| `--line-spacing <LINE_SPACING>` | value | Default: `1.35` | Line spacing multiplier for multi-line text |
| `--rotation <ROTATION>` | value | Default: `0` | Text rotation angle in degrees |
| `--mirror-x` | flag | — | Mirror text horizontally across X (for stamps/molds/bottom inlays) |
| `--construction` | flag | — | Mark entity as construction geometry |
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-sketch-move-entity"></a>
##### `chipcutter sketch move-entity`

Move a sketch entity in XY (`--dx`/`--dy` or `--to-x`/`--to-y`) and/or reorder its list slot (`--to-slot`)

```bash
chipcutter sketch move-entity [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--sketch <SKETCH>` | required, value | — | Target Sketch (ID, name, or 0-based index) |
| `--entity <ENTITY>` | required, value | — | Target entity (ID, name, or 0-based index) |
| `--dx <DX>` | value | — | Delta X translation (`mm`) |
| `--dy <DY>` | value | — | Delta Y translation (`mm`) |
| `--to-x <TO_X>` | value | — | Absolute X coordinate (`mm` or expression) |
| `--to-y <TO_Y>` | value | — | Absolute Y coordinate (`mm` or expression) |
| `--to-slot <TO_SLOT>` | value | — | Optional destination 0-based index to reorder the entity within the sketch |
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-sketch-set-construction"></a>
##### `chipcutter sketch set-construction`

Toggle whether a sketch entity is reference-only construction geometry

```bash
chipcutter sketch set-construction [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--sketch <SKETCH>` | required, value | — | Target Sketch (ID, name, or 0-based index) |
| `--entity <ENTITY>` | required, value | — | Target entity (ID, name, or 0-based index) |
| `--value <VALUE>` | value | Default: `true`<br>Values: `true`, `false` | Construction flag value (`true` or `false`) |
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-sketch-remove-entity"></a>
##### `chipcutter sketch remove-entity`

Remove an entity from a Sketch Layer

```bash
chipcutter sketch remove-entity [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--sketch <SKETCH>` | required, value | — | Target Sketch (ID, name, or 0-based index) |
| `--entity <ENTITY>` | required, value | — | Target entity (ID, name, or 0-based index) |
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-sketch-duplicate-entity"></a>
##### `chipcutter sketch duplicate-entity`

Duplicate an entity directly beneath it inside a Sketch Layer

```bash
chipcutter sketch duplicate-entity [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--sketch <SKETCH>` | required, value | — | Target Sketch (ID, name, or 0-based index) |
| `--entity <ENTITY>` | required, value | — | Source entity (ID, name, or 0-based index) |
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-sketch-rebuild"></a>
##### `chipcutter sketch rebuild`

Re-evaluate parametric expressions and rebuild planar regions across one or all sketches

```bash
chipcutter sketch rebuild [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--sketch <SKETCH>` | value | — | Optional Sketch filter (rebuilds all sketches in the project if omitted) |
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-sketch-extract-features"></a>
##### `chipcutter sketch extract-features`

Extract 2.5D CAM features from a sketch against a Setup (validating spindle-axis alignment)

```bash
chipcutter sketch extract-features [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file or `.chipz` bundle |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--sketch <SKETCH>` | required, value | — | Target Sketch (ID, name, or 0-based index) |
| `--setup <SETUP>` | value | — | Target Setup (ID, name, or 0-based index; defaults to sketch's anchored Setup) |
| `--sub-layer <SUB_LAYER>` | value | — | Optional sub-layer filter within the sketch |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-sketch-transform"></a>
##### `chipcutter sketch transform`

Scale, fit, rotate, translate, or center an entire Sketch Layer as a 2D group

```bash
chipcutter sketch transform [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--sketch <SKETCH>` | required, value | — | Target Sketch (ID, name, or 0-based index) |
| `--scale <SCALE>` | value | — | Uniform scale factor (> 0.0) |
| `--fit-width <FIT_WIDTH>` | value | — | Fit group bounding box width to target millimeters (> 0.0) |
| `--fit-height <FIT_HEIGHT>` | value | — | Fit group bounding box height to target millimeters (> 0.0) |
| `--dx <DX>` | value | Default: `0` | X translation delta in millimeters |
| `--dy <DY>` | value | Default: `0` | Y translation delta in millimeters |
| `--rotate <ROTATE>` | value | Default: `0` | Counter-clockwise group rotation in degrees |
| `--anchor <ANCHOR>` | value | Default: `group-center` | Scale/rotation pivot anchor (`group-center` or `origin`) |
| `--center-origin` | flag | — | Center post-scale/rotate group bounding box at `(0, 0)` before applying `--dx`/`--dy` |
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (defaults to overwriting `<project>`) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-sketch-import-2d"></a>
##### `chipcutter sketch import-2d`

Import a 2D DXF or SVG drawing into a Sketch Layer with optional group scale/fit/center/rotate

```bash
chipcutter sketch import-2d [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--input <INPUT>` | required, value | — | Input `.dxf` or `.svg` 2D vector file |
| `--setup <SETUP>` | value | — | Associated Setup (ID, name, or 0-based index; defaults to first setup) |
| `--name <NAME>` | value | — | Optional display name for the imported Sketch Layer |
| `--units <UNITS>` | value | Default: `auto` | Vector unit override (`auto`, `auto_in`, `mm`, `in`, `cm`) |
| `--svg-dpi <SVG_DPI>` | value | Default: `96` | SVG unitless pixel DPI (`96` CSS/Inkscape, `72` Illustrator, `90` legacy Inkscape) |
| `--join-tol <JOIN_TOL>` | value | Default: `0.05` | Endpoint gap-healing join tolerance in millimeters (`0.05` default) |
| `--scale <SCALE>` | value | — | Optional uniform scale factor (> 0.0) applied immediately after import |
| `--fit-width <FIT_WIDTH>` | value | — | Optional target width in millimeters (> 0.0) applied immediately after import |
| `--fit-height <FIT_HEIGHT>` | value | — | Optional target height in millimeters (> 0.0) applied immediately after import |
| `--center-origin` | flag | — | Center imported drawing bounding box at `(0, 0)` after scaling/rotation |
| `--rotate <ROTATE>` | value | Default: `0` | Counter-clockwise rotation in degrees applied immediately after import |
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (defaults to overwriting `<project>`) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-op"></a>
#### `chipcutter op`

CAM operation authoring & toolpath inspection (`list`, `inspect`, `inspect-toolpath`, `add`, `edit`, `select`, `set-tabs`, `materialize-preset`, `suppress`, `unsuppress`, `duplicate`, `remove`, `reorder`)

```bash
chipcutter op <COMMAND>
```

| Subcommand | Summary |
|---|---|
| [`list`](#cmd-op-list) | List operations in a project (optionally filtered to one Setup) |
| [`inspect`](#cmd-op-inspect) | Inspect full operation details, selections, heights, passes, and strategy parameters |
| [`inspect-toolpath`](#cmd-op-inspect-toolpath) | Inspect generated toolpath geometry, Z-levels, stepover/cusp, entry modes, kinematics, and optional clearances |
| [`add`](#cmd-op-add) | Add a new CAM operation of any of the 18 strategies (plus `adaptive-2d`) to a Setup |
| [`edit`](#cmd-op-edit) | Edit an existing operation's tool, preset, heights, passes, strategy params, rest, or feed-opt (propagating Rest DAG dirty flags) |
| [`select`](#cmd-op-select) | Bind 3D B-Rep faces/edges/holes or 2D sketch regions/entities/layers to an operation |
| [`suppress`](#cmd-op-suppress) | Suppress an operation so it is excluded from generation/simulation/posting |
| [`unsuppress`](#cmd-op-unsuppress) | Unsuppress a suppressed operation |
| [`duplicate`](#cmd-op-duplicate) | Duplicate an operation immediately below it (propagating Rest DAG dirty flags) |
| [`remove`](#cmd-op-remove) | Remove an operation from its Setup (propagating Rest DAG dirty flags) |
| [`reorder`](#cmd-op-reorder) | Reorder an operation to a destination 0-based index within its Setup (propagating Rest DAG dirty flags) |
| [`set-tabs`](#cmd-op-set-tabs) | Configure holding tabs (`enabled`, automatic/manual placement, and manual tab anchors) on a `contour-2d` operation |
| [`materialize-preset`](#cmd-op-materialize-preset) | Materialize a physics-derived cutting preset onto an operation's tool and clear manual feed overrides |

<a id="cmd-op-list"></a>
##### `chipcutter op list`

List operations in a project (optionally filtered to one Setup)

```bash
chipcutter op list [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file or `.chipz` bundle |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--setup <SETUP>` | value | — | Optional Setup filter (0-based index, ID, or name) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-op-inspect"></a>
##### `chipcutter op inspect`

Inspect full operation details, selections, heights, passes, and strategy parameters

```bash
chipcutter op inspect [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file or `.chipz` bundle |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--op <OP>` | required, value | — | Target operation (ID, name, or 0-based index) |
| `--setup <SETUP>` | value | — | Optional Setup disambiguator (0-based index, ID, or name) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-op-inspect-toolpath"></a>
##### `chipcutter op inspect-toolpath`

Inspect generated toolpath geometry, Z-levels, stepover/cusp, entry modes, kinematics, and optional clearances

```bash
chipcutter op inspect-toolpath [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file or `.chipz` bundle |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--op <OP>` | required, value | — | Target operation (ID, name, or 0-based index) |
| `--setup <SETUP>` | value | — | Optional Setup disambiguator (0-based index, ID, or name) |
| `--clearances` | flag | — | Compute minimum 3D/XY/Z clearances against fixtures, keep-outs, rotary chuck/tailstock, islands, walls, and relieved cutter necks |
| `--cl-bundle <CL_BUNDLE>` | value | — | Optional pre-generated CL-data bundle (`chipcutter generate --emit-cl`) to inspect without re-generating |
| `--require-generated` | flag | — | Require an existing CL-data bundle instead of auto-generating (returns `ungenerated-operation` if absent) |
| `--json` | flag | — | Emit structured JSON `ToolpathInspectionReport` to stdout |

<a id="cmd-op-add"></a>
##### `chipcutter op add`

Add a new CAM operation of any of the 18 strategies (plus `adaptive-2d`) to a Setup

```bash
chipcutter op add [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--setup <SETUP>` | value | — | Target Setup (0-based index, ID, or name; defaults to Setup 0) |
| `--strategy <STRATEGY>` | required, value | — | Operation strategy kind (all 18 strategies + `adaptive-2d`: `facing`, `contour-2d`, `pocket-2d`, `adaptive-2d`, `drill-bore`, `chamfer-trace`, `vcarve`, `waterline-3d`, `adaptive-3d`, `parallel-3d`, `scallop-3d`, `pencil-3d`, `deburr-3d`, `rotary-2linear`, `rotary-4axis-sim`, `thread-mill`, `slot-undercut`, `dovetail`, `undercut-3d`) |
| `--tool <TOOL>` | value | — | Optional cutting tool ID, number (`T1` / `1`), or name from project or unified global tool library (auto-selects first compatible tool if omitted) |
| `--config-dir <CONFIG_DIR>` | value | — | Override user configuration root directory for global tool/machine lookup |
| `--id <ID>` | value | — | Optional explicit operation ID |
| `--name <NAME>` | value | — | Optional operation display name |
| `--preset <PRESET>` | value | — | Optional preset ID override on the assigned tool (`auto` / `__auto_material__` selects dynamic physics-derived feeds/speeds; `none` clears) |
| `--clearance <CLEARANCE>` | value | — | Clearance Z height spec (e.g. `setup_clearance`, `stock_top+10`) |
| `--retract <RETRACT>` | value | — | Retract Z height spec (e.g. `setup_retract`, `stock_top+5`) |
| `--feed-height <FEED_HEIGHT>` | value | — | Feed Z height spec (e.g. `operation_top+2`) |
| `--top <TOP>` | value | — | Top Z height spec (e.g. `from_selection`, `stock_top`, `model_top+0.5`) |
| `--bottom <BOTTOM>` | value | — | Bottom Z height spec (e.g. `from_selection`, `model_bottom`, `stock_top-5`) |
| `--heights-json <HEIGHTS_JSON>` | value | — | Partial or full `OperationHeights` JSON patch (inline or `@file.json`) |
| `--stepdown <STEPDOWN>` | value | — | Maximum axial stepdown (`mm` or expression, e.g. `2.5` or `tool_d * 0.5`) |
| `--multiple-depths <MULTIPLE_DEPTHS>` | value | Values: `true`, `false` | Enable/disable multi-depth stepping (`true` or `false`) |
| `--stepover <STEPOVER>` | value | — | Strategy radial stepover / optimal load (`mm` or expression) |
| `--stock-radial <STOCK_RADIAL>` | value | — | Radial stock to leave (`mm` or expression) |
| `--stock-axial <STOCK_AXIAL>` | value | — | Axial stock to leave (`mm` or expression) |
| `--rpm <RPM>` | value | — | Override spindle speed (`RPM`) |
| `--feed <FEED>` | value | — | Override cutting feedrate (`mm/min`) |
| `--plunge-feed <PLUNGE_FEED>` | value | — | Override plunge feedrate (`mm/min`) |
| `--boundary-mode <BOUNDARY_MODE>` | value | — | 3D / Facing machining boundary mode (`stock`, `model-box`, `silhouette`, `selected`) |
| `--tool-containment <TOOL_CONTAINMENT>` | value | — | Tool containment relative to boundary (`center`, `inside`, `outside`) |
| `--boundary-offset <BOUNDARY_OFFSET>` | value | — | Boundary radial offset (`mm` or expression) |
| `--tabs-count <TABS_COUNT>` | value | — | Automatic holding tab count (`> 0` enables holding tabs on `contour_2d`; `0` disables) |
| `--tabs-width <TABS_WIDTH>` | value | — | Holding tab width (`mm` or expression) |
| `--tabs-height <TABS_HEIGHT>` | value | — | Holding tab height (`mm` or expression) |
| `--tabs-shape <TABS_SHAPE>` | value | — | Holding tab cross-section shape (`triangular` or `rectangular`) |
| `--shared-tabs <SHARED_TABS>` | value | Values: `true`, `false`<br>Arity: `0..=1` | Enable/disable shared holding tabs bridging closely spaced adjacent contours on `contour_2d` (`true` or `false`) |
| `--shared-tab-max-gap <SHARED_TAB_MAX_GAP>` | value | — | Maximum wall-to-wall gap for shared holding tab bridges on `contour_2d` (`mm` or expression) |
| `--rest-mode <REST_MODE>` | value | — | 2.5D Rest machining mode (`disabled`, `prev-tool`, `preceding`) |
| `--rest-prev-dia <REST_PREV_DIA>` | value | — | Previous cutter diameter for `--rest-mode prev-tool` (`mm` or expression) |
| `--rest-prev-stock <REST_PREV_STOCK>` | value | — | Previous stock-to-leave for `--rest-mode prev-tool` (`mm` or expression) |
| `--rest-sources <REST_SOURCES>` | value | — | Comma-separated upstream op IDs for `--rest-mode preceding` (empty = all preceding ops) |
| `--feed-opt <FEED_OPT>` | value | Values: `true`, `false` | Enable/disable engagement-aware feedrate optimization (`true` or `false`) |
| `--feed-opt-min-frac <FEED_OPT_MIN_FRAC>` | value | — | Minimum corner slowdown feed fraction (`0.15..=1.0`) |
| `--feed-opt-chip-thinning <FEED_OPT_CHIP_THINNING>` | value | Values: `true`, `false` | Enable/disable constant-chipload chip-thinning boost inside feed optimization |
| `--rotary-mode <ROTARY_MODE>` | value | — | Operation-level rotary mode (`none`, `indexed`, `wrap`) |
| `--rotary-angle <ROTARY_ANGLE>` | value | — | Indexed 3+1 rotary angle (`deg`) or wrap angular offset (`deg`) |
| `--wrap-radius <WRAP_RADIUS>` | value | — | Cylindrical wrap radius (`mm` or expression) for `--rotary-mode wrap` |
| `--params-json <PARAMS_JSON>` | value | — | Partial or full strategy parameter JSON patch merged into `Operation.strategy` (inline or `@file.json`) |
| `--passes-json <PASSES_JSON>` | value | — | Partial or full `PassesParams` JSON patch (inline or `@file.json`) |
| `--linking-json <LINKING_JSON>` | value | — | Partial or full `LinkingParams` JSON patch (inline or `@file.json`) |
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-op-edit"></a>
##### `chipcutter op edit`

Edit an existing operation's tool, preset, heights, passes, strategy params, rest, or feed-opt (propagating Rest DAG dirty flags)

```bash
chipcutter op edit [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--op <OP>` | required, value | — | Target operation (ID, name, or 0-based index) |
| `--setup <SETUP>` | value | — | Optional Setup disambiguator (0-based index, ID, or name) |
| `--name <NAME>` | value | — | Rename operation |
| `--tool <TOOL>` | value | — | Change assigned cutting tool (ID, number `T1`/`1`, or name from project or unified global tool library) |
| `--config-dir <CONFIG_DIR>` | value | — | Override user configuration root directory for global tool/machine lookup |
| `--clear-overrides` | flag | — | Clear all per-operation feed/speed overrides so preset values are inherited |
| `--preset <PRESET>` | value | — | Optional preset ID override on the assigned tool (`auto` / `__auto_material__` selects dynamic physics-derived feeds/speeds; `none` clears) |
| `--clearance <CLEARANCE>` | value | — | Clearance Z height spec (e.g. `setup_clearance`, `stock_top+10`) |
| `--retract <RETRACT>` | value | — | Retract Z height spec (e.g. `setup_retract`, `stock_top+5`) |
| `--feed-height <FEED_HEIGHT>` | value | — | Feed Z height spec (e.g. `operation_top+2`) |
| `--top <TOP>` | value | — | Top Z height spec (e.g. `from_selection`, `stock_top`, `model_top+0.5`) |
| `--bottom <BOTTOM>` | value | — | Bottom Z height spec (e.g. `from_selection`, `model_bottom`, `stock_top-5`) |
| `--heights-json <HEIGHTS_JSON>` | value | — | Partial or full `OperationHeights` JSON patch (inline or `@file.json`) |
| `--stepdown <STEPDOWN>` | value | — | Maximum axial stepdown (`mm` or expression, e.g. `2.5` or `tool_d * 0.5`) |
| `--multiple-depths <MULTIPLE_DEPTHS>` | value | Values: `true`, `false` | Enable/disable multi-depth stepping (`true` or `false`) |
| `--stepover <STEPOVER>` | value | — | Strategy radial stepover / optimal load (`mm` or expression) |
| `--stock-radial <STOCK_RADIAL>` | value | — | Radial stock to leave (`mm` or expression) |
| `--stock-axial <STOCK_AXIAL>` | value | — | Axial stock to leave (`mm` or expression) |
| `--rpm <RPM>` | value | — | Override spindle speed (`RPM`) |
| `--feed <FEED>` | value | — | Override cutting feedrate (`mm/min`) |
| `--plunge-feed <PLUNGE_FEED>` | value | — | Override plunge feedrate (`mm/min`) |
| `--boundary-mode <BOUNDARY_MODE>` | value | — | 3D / Facing machining boundary mode (`stock`, `model-box`, `silhouette`, `selected`) |
| `--tool-containment <TOOL_CONTAINMENT>` | value | — | Tool containment relative to boundary (`center`, `inside`, `outside`) |
| `--boundary-offset <BOUNDARY_OFFSET>` | value | — | Boundary radial offset (`mm` or expression) |
| `--tabs-count <TABS_COUNT>` | value | — | Automatic holding tab count (`> 0` enables holding tabs on `contour_2d`; `0` disables) |
| `--tabs-width <TABS_WIDTH>` | value | — | Holding tab width (`mm` or expression) |
| `--tabs-height <TABS_HEIGHT>` | value | — | Holding tab height (`mm` or expression) |
| `--tabs-shape <TABS_SHAPE>` | value | — | Holding tab cross-section shape (`triangular` or `rectangular`) |
| `--shared-tabs <SHARED_TABS>` | value | Values: `true`, `false`<br>Arity: `0..=1` | Enable/disable shared holding tabs bridging closely spaced adjacent contours on `contour_2d` (`true` or `false`) |
| `--shared-tab-max-gap <SHARED_TAB_MAX_GAP>` | value | — | Maximum wall-to-wall gap for shared holding tab bridges on `contour_2d` (`mm` or expression) |
| `--rest-mode <REST_MODE>` | value | — | 2.5D Rest machining mode (`disabled`, `prev-tool`, `preceding`) |
| `--rest-prev-dia <REST_PREV_DIA>` | value | — | Previous cutter diameter for `--rest-mode prev-tool` (`mm` or expression) |
| `--rest-prev-stock <REST_PREV_STOCK>` | value | — | Previous stock-to-leave for `--rest-mode prev-tool` (`mm` or expression) |
| `--rest-sources <REST_SOURCES>` | value | — | Comma-separated upstream op IDs for `--rest-mode preceding` (empty = all preceding ops) |
| `--feed-opt <FEED_OPT>` | value | Values: `true`, `false` | Enable/disable engagement-aware feedrate optimization (`true` or `false`) |
| `--feed-opt-min-frac <FEED_OPT_MIN_FRAC>` | value | — | Minimum corner slowdown feed fraction (`0.15..=1.0`) |
| `--feed-opt-chip-thinning <FEED_OPT_CHIP_THINNING>` | value | Values: `true`, `false` | Enable/disable constant-chipload chip-thinning boost inside feed optimization |
| `--rotary-mode <ROTARY_MODE>` | value | — | Operation-level rotary mode (`none`, `indexed`, `wrap`) |
| `--rotary-angle <ROTARY_ANGLE>` | value | — | Indexed 3+1 rotary angle (`deg`) or wrap angular offset (`deg`) |
| `--wrap-radius <WRAP_RADIUS>` | value | — | Cylindrical wrap radius (`mm` or expression) for `--rotary-mode wrap` |
| `--params-json <PARAMS_JSON>` | value | — | Partial or full strategy parameter JSON patch merged into `Operation.strategy` (inline or `@file.json`) |
| `--passes-json <PASSES_JSON>` | value | — | Partial or full `PassesParams` JSON patch (inline or `@file.json`) |
| `--linking-json <LINKING_JSON>` | value | — | Partial or full `LinkingParams` JSON patch (inline or `@file.json`) |
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-op-select"></a>
##### `chipcutter op select`

Bind 3D B-Rep faces/edges/holes or 2D sketch regions/entities/layers to an operation

```bash
chipcutter op select [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--op <OP>` | required, value | — | Target operation (ID, name, or 0-based index) |
| `--setup <SETUP>` | value | — | Optional Setup disambiguator |
| `--model <MODEL>` | value | — | Optional target part model ID for 3D CAD face/edge/hole selection (defaults to the primary part model) |
| `--faces <FACES>` | value | — | Comma-separated 3D planar face IDs (e.g. `0,3`) |
| `--edges <EDGES>` | value | — | Comma-separated 3D edge loop IDs (e.g. `12,13`) |
| `--holes <HOLES>` | value | — | Comma-separated 3D cylindrical hole face IDs (e.g. `4,5`) |
| `--sketches <SKETCHES>` | value | — | Comma-separated sketch specs (`<sk>`, `<sk>:<sublayer>`, `<sk>/region/<id>`, `<sk>/entity/<id>`, `<sk>/<id>`) |
| `--part-outer-silhouettes <PART_OUTER_SILHOUETTES>` | value | Arity: `0..=1` | Select outer 2D XY perimeter silhouettes of all included 3D parts (pass bare flag or `all`, or comma-separated part selectors `<model_id>[:<body_idx>][#<instance_id>]`) |
| `--reverse` | flag | — | Reverse direction on newly added contour/sketch curve selections |
| `--side-flip` | flag | — | Flip offset side on newly added contour/sketch curve selections |
| `--clear` | flag | — | Clear existing selections before adding new ones |
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-op-suppress"></a>
##### `chipcutter op suppress`

Suppress an operation so it is excluded from generation/simulation/posting

```bash
chipcutter op suppress [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--op <OP>` | required, value | — | Target operation (ID, name, or 0-based index) |
| `--setup <SETUP>` | value | — | Optional Setup disambiguator |
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-op-unsuppress"></a>
##### `chipcutter op unsuppress`

Unsuppress a suppressed operation

```bash
chipcutter op unsuppress [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--op <OP>` | required, value | — | Target operation (ID, name, or 0-based index) |
| `--setup <SETUP>` | value | — | Optional Setup disambiguator |
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-op-duplicate"></a>
##### `chipcutter op duplicate`

Duplicate an operation immediately below it (propagating Rest DAG dirty flags)

```bash
chipcutter op duplicate [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--op <OP>` | required, value | — | Target operation (ID, name, or 0-based index) |
| `--setup <SETUP>` | value | — | Optional Setup disambiguator |
| `--name <NAME>` | value | — | Optional display name for the duplicated operation |
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-op-remove"></a>
##### `chipcutter op remove`

Remove an operation from its Setup (propagating Rest DAG dirty flags)

```bash
chipcutter op remove [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--op <OP>` | required, value | — | Target operation (ID, name, or 0-based index) |
| `--setup <SETUP>` | value | — | Optional Setup disambiguator |
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-op-reorder"></a>
##### `chipcutter op reorder`

Reorder an operation to a destination 0-based index within its Setup (propagating Rest DAG dirty flags)

```bash
chipcutter op reorder [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--op <OP>` | required, value | — | Target operation (ID, name, or 0-based index) |
| `--setup <SETUP>` | value | — | Optional Setup disambiguator |
| `--to <TO>` | required, value | — | Destination 0-based index within the Setup |
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-op-set-tabs"></a>
##### `chipcutter op set-tabs`

Configure holding tabs (`enabled`, automatic/manual placement, and manual tab anchors) on a `contour-2d` operation

```bash
chipcutter op set-tabs [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--op <OP>` | required, value | — | Target `contour-2d` operation (ID, name, or 0-based index) |
| `--setup <SETUP>` | value | — | Optional Setup disambiguator (0-based index, ID, or name) |
| `--enabled <ENABLED>` | value | Values: `true`, `false` | Enable or disable holding tabs (`true` or `false`) |
| `--placement <PLACEMENT>` | value | — | Tab placement mode (`auto` or `manual`) |
| `--count <COUNT>` | value | — | Automatic holding tab count per contour (implies `--placement auto`, `by_spacing = false`) |
| `--spacing <SPACING>` | value | — | Automatic target spacing between holding tabs (`mm` or expression; implies `--placement auto`, `by_spacing = true`) |
| `--manual-anchors-json <MANUAL_ANCHORS_JSON>` | value | — | Manual holding-tab anchors JSON array (`Vec<ManualTabAnchor>`, inline or `@file.json`) |
| `--clear-anchors` | flag | — | Clear all manual holding-tab anchors (`[]`) |
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-op-materialize-preset"></a>
##### `chipcutter op materialize-preset`

Materialize a physics-derived cutting preset onto an operation's tool and clear manual feed overrides

```bash
chipcutter op materialize-preset [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--op <OP>` | required, value | — | Target operation (ID, name, or 0-based index) |
| `--setup <SETUP>` | value | — | Optional Setup disambiguator (0-based index, ID, or name) |
| `--max-spindle-rpm <MAX_SPINDLE_RPM>` | value | — | Optional explicit spindle RPM ceiling (defaults to the project machine's `spindle_max_rpm` when configured) |
| `--config-dir <CONFIG_DIR>` | value | — | Override user configuration root directory for global tool/machine lookup |
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-keepout"></a>
#### `chipcutter keepout`

Shared Avoid / Keep-Out region authoring (`list`, `add`, `edit`, `remove`, `link`, `unlink`, `apply-to-setup`, `promote`, `detach`, `reorder`)

```bash
chipcutter keepout <COMMAND>
```

| Subcommand | Summary |
|---|---|
| [`list`](#cmd-keepout-list) | List all reusable Shared Avoid / Keep-Out regions in a project |
| [`add`](#cmd-keepout-add) | Add a named Shared Avoid / Keep-Out region (from sketch, CAD face/edge/hole, fixture IDs, or a 3D box) |
| [`edit`](#cmd-keepout-edit) | Edit a Shared Avoid / Keep-Out region's name, clearances, geometry, or suppressed state |
| [`remove`](#cmd-keepout-remove) | Delete a Shared Avoid / Keep-Out region and prune references across all operations |
| [`link`](#cmd-keepout-link) | Link a Shared Avoid / Keep-Out region to an operation |
| [`unlink`](#cmd-keepout-unlink) | Unlink a Shared Avoid / Keep-Out region from an operation |
| [`apply-to-setup`](#cmd-keepout-apply-to-setup) | Apply a Shared Keep-Out region and/or `avoid_all_fixtures` across every operation in a Setup |
| [`promote`](#cmd-keepout-promote) | Promote an operation's local keep-out geometry/fixtures into a reusable Shared Keep-Out region and link it |
| [`detach`](#cmd-keepout-detach) | Copy a linked Shared Keep-Out region into an operation's local avoid list and unlink the shared region |
| [`reorder`](#cmd-keepout-reorder) | Reorder a Shared Keep-Out region to a destination 0-based index in the project list |

<a id="cmd-keepout-list"></a>
##### `chipcutter keepout list`

List all reusable Shared Avoid / Keep-Out regions in a project

```bash
chipcutter keepout list [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file or `.chipz` bundle |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-keepout-add"></a>
##### `chipcutter keepout add`

Add a named Shared Avoid / Keep-Out region (from sketch, CAD face/edge/hole, fixture IDs, or a 3D box)

```bash
chipcutter keepout add [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--name <NAME>` | value | — | Display name for the keep-out region |
| `--id <ID>` | value | — | Optional explicit keep-out ID |
| `--sketches <SKETCHES>` | value | — | Comma-separated sketch specs (`<sk>`, `<sk>:<sublayer>`, `<sk>/region/<id>`, `<sk>/entity/<id>`) |
| `--faces <FACES>` | value | — | Comma-separated 3D planar face IDs |
| `--edges <EDGES>` | value | — | Comma-separated 3D closed loop edge IDs |
| `--holes <HOLES>` | value | — | Comma-separated 3D cylindrical hole face IDs |
| `--fixtures <FIXTURES>` | value | — | Comma-separated existing Setup fixture IDs to include in this keep-out region |
| `--box <BOX_SPEC>` | value | — | Optional 3D keep-out box `cx,cy,cz,sx,sy,sz` (`mm` in Setup WCS; creates a `BoxKeepOut` fixture on `--setup` and binds it) |
| `--setup <SETUP>` | value | — | Target Setup for `--box` fixture creation (defaults to Setup 0) |
| `--yaw <YAW>` | value | Default: `0` | Optional yaw rotation in degrees for `--box` |
| `--radial-clearance <RADIAL_CLEARANCE>` | value | — | Optional radial clearance override (`mm` or expression) |
| `--axial-clearance <AXIAL_CLEARANCE>` | value | — | Optional axial clearance override (`mm` or expression) |
| `--suppressed` | flag | — | Create the keep-out region initially suppressed |
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-keepout-edit"></a>
##### `chipcutter keepout edit`

Edit a Shared Avoid / Keep-Out region's name, clearances, geometry, or suppressed state

```bash
chipcutter keepout edit [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--id <ID>` | required, value | — | Target keep-out region (ID, name, or 0-based index) |
| `--name <NAME>` | value | — | Rename keep-out region |
| `--radial-clearance <RADIAL_CLEARANCE>` | value | — | Set or clear (`none`) radial clearance override (`mm` or expression) |
| `--axial-clearance <AXIAL_CLEARANCE>` | value | — | Set or clear (`none`) axial clearance override (`mm` or expression) |
| `--suppressed <SUPPRESSED>` | value | Values: `true`, `false` | Set suppressed flag (`true` or `false`) |
| `--sketches <SKETCHES>` | value | — | Comma-separated sketch specs to add |
| `--faces <FACES>` | value | — | Comma-separated 3D planar face IDs to add |
| `--edges <EDGES>` | value | — | Comma-separated 3D edge loop IDs to add |
| `--holes <HOLES>` | value | — | Comma-separated 3D hole face IDs to add |
| `--fixtures <FIXTURES>` | value | — | Comma-separated fixture IDs to add |
| `--clear-geometry` | flag | — | Clear existing selections and fixture IDs before applying additions |
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-keepout-remove"></a>
##### `chipcutter keepout remove`

Delete a Shared Avoid / Keep-Out region and prune references across all operations

```bash
chipcutter keepout remove [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--id <ID>` | required, value | — | Target keep-out region (ID, name, or 0-based index) |
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-keepout-link"></a>
##### `chipcutter keepout link`

Link a Shared Avoid / Keep-Out region to an operation

```bash
chipcutter keepout link [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--id <ID>` | required, value | — | Target keep-out region (ID, name, or 0-based index) |
| `--op <OP>` | required, value | — | Target operation (ID, name, or 0-based index) |
| `--setup <SETUP>` | value | — | Optional Setup disambiguator |
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-keepout-unlink"></a>
##### `chipcutter keepout unlink`

Unlink a Shared Avoid / Keep-Out region from an operation

```bash
chipcutter keepout unlink [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--id <ID>` | required, value | — | Target keep-out region (ID, name, or 0-based index) |
| `--op <OP>` | required, value | — | Target operation (ID, name, or 0-based index) |
| `--setup <SETUP>` | value | — | Optional Setup disambiguator |
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-keepout-apply-to-setup"></a>
##### `chipcutter keepout apply-to-setup`

Apply a Shared Keep-Out region and/or `avoid_all_fixtures` across every operation in a Setup

```bash
chipcutter keepout apply-to-setup [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--setup <SETUP>` | value | — | Target Setup (0-based index, ID, or name; defaults to Setup 0) |
| `--id <ID>` | value | — | Optional Shared Keep-Out ID to link (or unlink with `--unlink`) across all operations in the Setup |
| `--unlink` | flag | — | When `--id` is set, unlink it from all operations in the Setup instead of linking |
| `--avoid-all-fixtures <AVOID_ALL_FIXTURES>` | value | Values: `true`, `false` | Set `op.avoid.avoid_all_fixtures` across all operations in the Setup (defaults to `true` when `--id` is omitted) |
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-keepout-promote"></a>
##### `chipcutter keepout promote`

Promote an operation's local keep-out geometry/fixtures into a reusable Shared Keep-Out region and link it

```bash
chipcutter keepout promote [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--op <OP>` | required, value | — | Source operation containing local keep-out geometry/fixtures (ID, name, or 0-based index) |
| `--setup <SETUP>` | value | — | Optional Setup disambiguator (0-based index, ID, or name) |
| `--name <NAME>` | value | — | Optional display name for the newly promoted Shared Keep-Out region |
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-keepout-detach"></a>
##### `chipcutter keepout detach`

Copy a linked Shared Keep-Out region into an operation's local avoid list and unlink the shared region

```bash
chipcutter keepout detach [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--id <ID>` | required, value | — | Target Shared Keep-Out region (ID, name, or 0-based index) |
| `--op <OP>` | required, value | — | Target operation to detach into local keep-out geometry (ID, name, or 0-based index) |
| `--setup <SETUP>` | value | — | Optional Setup disambiguator (0-based index, ID, or name) |
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-keepout-reorder"></a>
##### `chipcutter keepout reorder`

Reorder a Shared Keep-Out region to a destination 0-based index in the project list

```bash
chipcutter keepout reorder [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--id <ID>` | required, value | — | Target Shared Keep-Out region (ID, name, or 0-based index) |
| `--to <TO>` | required, value | — | Destination 0-based index in the project's Shared Keep-Out list |
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-workholding"></a>
#### `chipcutter workholding`

3D workholding fixture & wizard utilities (`list`, `add-vise`, `add-vblock`, `add-parallels`, `add-block-123`, `add-clamp`, `add-spoilboard`, `add-plate`, `add-pin`, `edit-pin`, `add-plate-clamp`, `edit-plate-clamp`, `add-rotary`, `add-model`, `edit`, `duplicate`, `reorder`, `set-auto-avoid`, `remove`, `flip-jig`, `plate-flip-wizard`, `soft-jaws`)

```bash
chipcutter workholding <COMMAND>
```

| Subcommand | Summary |
|---|---|
| [`list`](#cmd-workholding-list) | List all configured Setup fixtures, resolved WCS bounding boxes, margins, and triangle counts |
| [`add-vise`](#cmd-workholding-add-vise) | Add a parametric two-jaw machinist vise (generic or Inception Low Profile preset, with optional step shelves, body & parallels) to a Setup |
| [`add-vblock`](#cmd-workholding-add-vblock) | Add a parametric precision V-block cradle (with analytic round/square-diamond seating & optional overhead bridge clamp) to a Setup |
| [`add-parallels`](#cmd-workholding-add-parallels) | Add a matched pair of machinist parallels elevating stock with an open central through-cut channel to a Setup |
| [`add-block-123`](#cmd-workholding-add-block-123) | Add precision imperial (`1x2x3 in`) or metric (`25x50x75 mm`) 1-2-3 setup blocks in any face-up orientation to a Setup |
| [`add-clamp`](#cmd-workholding-add-clamp) | Add a parametric toe / strap clamp (with heel riser and T-slot stud tower) to a Setup |
| [`add-spoilboard`](#cmd-workholding-add-spoilboard) | Add a sacrificial MDF / tooling-plate spoilboard beneath a Setup's stock |
| [`add-plate`](#cmd-workholding-add-plate) | Add a parametric modular fixture plate (SMW metric/imperial/micro or custom grid) to a Setup |
| [`add-pin`](#cmd-workholding-add-pin) | Add a grid-snapped locating dowel pin to an existing modular fixture plate |
| [`edit-pin`](#cmd-workholding-edit-pin) | Edit an existing locating dowel pin on a modular fixture plate |
| [`add-plate-clamp`](#cmd-workholding-add-plate-clamp) | Add a grid-snapped low-profile bolt-down clamp to an existing modular fixture plate |
| [`edit-plate-clamp`](#cmd-workholding-edit-plate-clamp) | Edit an existing bolt-down clamp on a modular fixture plate |
| [`add-rotary`](#cmd-workholding-add-rotary) | Add a built-in 4th-axis rotary module fixture (headstock, 3-jaw/4-jaw chuck, optional tailstock & base plate) to a Setup |
| [`add-model`](#cmd-workholding-add-model) | Attach an imported 3D fixture model (STEP/STL/OBJ/3MF) to a Setup as an `ImportedModel` fixture |
| [`edit`](#cmd-workholding-edit) | Edit an existing Setup fixture's name, enabled state, clearance, pose, or archetype fields |
| [`duplicate`](#cmd-workholding-duplicate) | Duplicate an existing Setup fixture immediately below it with a collision-free ID and spatial offset |
| [`reorder`](#cmd-workholding-reorder) | Reorder a Setup fixture to a destination 0-based index |
| [`set-auto-avoid`](#cmd-workholding-set-auto-avoid) | Enable or disable automatic rapid-lift fixture avoidance on a Setup |
| [`remove`](#cmd-workholding-remove) | Remove a configured fixture (or a single pin/clamp via `--hardware-id`) from a Setup |
| [`flip-jig`](#cmd-workholding-flip-jig) | Generate symmetric two-sided dowel-pin registration holes, Op-1 pin drilling, spoilboard setup, and paired 180° Op-2 flip setup |
| [`plate-flip-wizard`](#cmd-workholding-plate-flip-wizard) | Run the Vise-to-Fixture-Plate Dowel Flip Wizard (Setup 0 vise dowel prep, Setup 1 plate + pins/clamps/probed WCS, and 180°-flipped Setup 2) |
| [`soft-jaws`](#cmd-workholding-soft-jaws) | Generate contoured CNC-machinable soft-jaw Setup and/or watertight 3D-printable `.stl` soft jaws |

<a id="cmd-workholding-list"></a>
##### `chipcutter workholding list`

List all configured Setup fixtures, resolved WCS bounding boxes, margins, and triangle counts

```bash
chipcutter workholding list [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file or `.chipz` bundle |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--setup <SETUP>` | value | — | Optional Setup filter (0-based index, Setup ID, or Setup name) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-workholding-add-vise"></a>
##### `chipcutter workholding add-vise`

Add a parametric two-jaw machinist vise (generic or Inception Low Profile preset, with optional step shelves, body & parallels) to a Setup

```bash
chipcutter workholding add-vise [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--setup <SETUP>` | value | — | Target Setup (0-based index, ID, or name; defaults to Setup 0) |
| `--name <NAME>` | value | — | Optional display name for the vise fixture |
| `--preset <PRESET>` | value | Default: `generic` | Built-in machinist vise catalog preset (`generic`, `inception-low-profile`) |
| `--jaw-mode <JAW_MODE>` | value | Default: `serrated` | Reversible jaw face mode for presets such as `inception-low-profile` (`serrated`, `step-smooth-3mm`) |
| `--include-body <INCLUDE_BODY>` | value | Values: `true`, `false`<br>Arity: `0..=1` | Include watertight vise base body beneath the jaws (`true`/`false`; defaults `true` for `inception-low-profile`, `false` for `generic`) |
| `--no-body` | flag | — | Explicitly omit the vise base body beneath the jaws |
| `--axis <AXIS>` | value | Default: `y` | Clamp axis (`y` = front/rear jaws default, `x` = left/right jaws) |
| `--jaw-width <JAW_WIDTH>` | value | — | Jaw width along the non-clamping axis (`mm`; defaults to preset: `100` generic, `75` inception-low-profile) |
| `--jaw-thickness <JAW_THICKNESS>` | value | — | Thickness of each jaw plate (`mm`; defaults to preset: `18` generic, `14` inception-low-profile) |
| `--jaw-height <JAW_HEIGHT>` | value | — | Total jaw height (`mm`; defaults to preset: `38` generic, `20` inception-low-profile) |
| `--grip-depth <GRIP_DEPTH>` | value | — | Height of stock bottom gripped upward inside jaws (`mm`; defaults to preset & jaw mode) |
| `--step-depth <STEP_DEPTH>` | value | — | Optional inward step-shelf depth under stock bottom (`mm`; defaults to `3.0` for `step-smooth-3mm`, else `0.0`) |
| `--step-height <STEP_HEIGHT>` | value | — | Optional step-shelf vertical thickness below stock bottom (`mm`; defaults to `3.0` for `step-smooth-3mm`, else `0.0`) |
| `--parallels` | flag | — | Include a pair of machinist parallels beneath the workpiece |
| `--parallel-thickness <PARALLEL_THICKNESS>` | value | Default: `3.175` | Thickness of each parallel bar (`mm`) |
| `--fixed-side <FIXED_SIDE>` | value | Default: `positive` | Stationary fixed jaw side (`positive` = rear/+Y default, `negative` = front/-Y) |
| `--clearance <CLEARANCE>` | value | Default: `1` | Safety clearance margin halo (`mm`) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-workholding-add-vblock"></a>
##### `chipcutter workholding add-vblock`

Add a parametric precision V-block cradle (with analytic round/square-diamond seating & optional overhead bridge clamp) to a Setup

```bash
chipcutter workholding add-vblock [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--setup <SETUP>` | value | — | Target Setup (0-based index, ID, or name; defaults to Setup 0) |
| `--name <NAME>` | value | — | Optional display name for the V-block fixture |
| `--axis <AXIS>` | value | Default: `x` | V-groove axis (`x` = groove along WCS X default, `y` = groove along WCS Y) |
| `--v-angle <V_ANGLE>` | value | Default: `90` | Included V-groove angle (`deg`, validated in `[30, 150]`) |
| `--width <WIDTH>` | value | Default: `50` | Overall V-block width transverse to the groove (`mm`) |
| `--length <LENGTH>` | value | Default: `60` | Individual V-block length along the groove (`mm`) |
| `--height <HEIGHT>` | value | Default: `40` | Overall V-block height from base to top flat shoulders (`mm`) |
| `--groove-depth <GROOVE_DEPTH>` | value | Default: `18` | Vertical V-groove depth downward from top shoulders (`mm`) |
| `--pair-count <PAIR_COUNT>` | value | Default: `1` | Number of matched V-blocks along `--axis` (`1` single block or `2` matched pair) |
| `--pair-spacing <PAIR_SPACING>` | value | Default: `0` | Center-to-center spacing along `--axis` when `--pair-count 2` (`0` = auto-span stock ends) |
| `--stock-profile <STOCK_PROFILE>` | value | Default: `round` | Seated stock cross-section profile (`round`, `square-diamond`) |
| `--seat-mode <SEAT_MODE>` | value | Default: `auto` | Vertical seating mode (`auto` = seat tangent in V-cradle, `explicit-z` = place shoulders at Z datum) |
| `--bridge-clamp <BRIDGE_CLAMP>` | value | Values: `true`, `false`<br>Arity: `0..=1` | Include an overhead yoke/bridge strap clamp with vertical clamping screw (`true`/`false`) |
| `--no-bridge-clamp` | flag | — | Explicitly omit the overhead bridge clamp |
| `--offset-x <OFFSET_X>` | value | Default: `0` | Center X offset relative to stock center (`mm`) |
| `--offset-y <OFFSET_Y>` | value | Default: `0` | Center Y offset relative to stock center (`mm`) |
| `--z-ref <Z_REF>` | value | Default: `stock_bottom` | Z datum reference when `--seat-mode explicit-z` (`stock_bottom`, `stock_top`, `wcs_origin`) |
| `--z-offset <Z_OFFSET>` | value | Default: `0` | Signed vertical Z offset (`mm`) |
| `--clearance <CLEARANCE>` | value | Default: `1` | Safety clearance margin halo (`mm`) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-workholding-add-parallels"></a>
##### `chipcutter workholding add-parallels`

Add a matched pair of machinist parallels elevating stock with an open central through-cut channel to a Setup

```bash
chipcutter workholding add-parallels [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--setup <SETUP>` | value | — | Target Setup (0-based index, ID, or name; defaults to Setup 0) |
| `--name <NAME>` | value | — | Optional display name for the parallels pair fixture |
| `--preset <PRESET>` | value | Default: `thin-3mm` | Machinist parallels preset (`thin-eighth`, `thin-3mm`, `heavy-quarter`, `heavy-6mm`, `custom`) |
| `--axis <AXIS>` | value | Default: `y` | Clamping axis across which the twin bars are spaced (`y` = bars run along X default, `x` = bars run along Y) |
| `--width <WIDTH>` | value | — | Optional parallel bar thickness override across `--axis` (`mm`; defaults to preset) |
| `--height <HEIGHT>` | value | — | Optional parallel bar vertical elevation height override (`mm`; defaults to preset) |
| `--length <LENGTH>` | value | — | Optional parallel bar length override (`mm`; defaults to preset) |
| `--auto-space <AUTO_SPACE>` | value | Values: `true`, `false`<br>Arity: `0..=1` | Auto-align outer bar faces flush with the stock clamping edges (`true`/`false`; defaults `true` unless `--spacing` is set) |
| `--spacing <SPACING>` | value | — | Explicit outer-to-outer span across `--axis` (`mm`; disables auto-spacing when set) |
| `--z-ref <Z_REF>` | value | Default: `stock_bottom` | Top supporting face Z datum reference (`stock_bottom` default, `stock_top`, `wcs_origin`) |
| `--z-offset <Z_OFFSET>` | value | Default: `0` | Signed vertical Z offset from `--z-ref` (`mm`) |
| `--clearance <CLEARANCE>` | value | Default: `1` | Safety clearance margin halo (`mm`) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-workholding-add-block-123"></a>
##### `chipcutter workholding add-block-123`

Add precision imperial (`1x2x3 in`) or metric (`25x50x75 mm`) 1-2-3 setup blocks in any face-up orientation to a Setup

```bash
chipcutter workholding add-block-123 [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--setup <SETUP>` | value | — | Target Setup (0-based index, ID, or name; defaults to Setup 0) |
| `--name <NAME>` | value | — | Optional display name for the 1-2-3 setup block fixture |
| `--standard <STANDARD>` | value | Default: `imperial` | Dimensional standard (`imperial` = 25.4x50.8x76.2 mm, `metric` = 25x50x75 mm) |
| `--orientation <ORIENTATION>` | value | Default: `1-up` | Face-up orientation (`1-up` = 1"/25 mm tall, `2-up` = 2"/50 mm tall, `3-up` = 3"/75 mm tall) |
| `--layout <LAYOUT>` | value | Default: `single` | Shop-floor arrangement (`single` default, `riser-pair`, `end-stop`) |
| `--x <X>` | value | Default: `0` | Anchor X coordinate or stock-relative X offset (`mm`) |
| `--y <Y>` | value | Default: `0` | Anchor Y coordinate or stock-relative Y offset (`mm`) |
| `--pair-spacing <PAIR_SPACING>` | value | Default: `80` | Center-to-center spacing between twin riser blocks when `--layout riser-pair` (`mm`) |
| `--yaw <YAW>` | value | Default: `0` | Yaw rotation in Setup XY plane (`deg`) |
| `--z-ref <Z_REF>` | value | Default: `stock_bottom` | Z datum reference (`stock_bottom` default, `stock_top`, `wcs_origin`) |
| `--z-offset <Z_OFFSET>` | value | Default: `0` | Signed vertical Z offset from `--z-ref` (`mm`) |
| `--clearance <CLEARANCE>` | value | Default: `1` | Safety clearance margin halo (`mm`) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-workholding-add-clamp"></a>
##### `chipcutter workholding add-clamp`

Add a parametric toe / strap clamp (with heel riser and T-slot stud tower) to a Setup

```bash
chipcutter workholding add-clamp [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--setup <SETUP>` | value | — | Target Setup (0-based index, ID, or name; defaults to Setup 0) |
| `--name <NAME>` | value | — | Optional display name for the clamp fixture |
| `--x <X>` | required, value | — | Clamp nose contact X coordinate in Setup WCS (`mm`) |
| `--y <Y>` | required, value | — | Clamp nose contact Y coordinate in Setup WCS (`mm`) |
| `--yaw <YAW>` | value | Default: `0` | Outward approach yaw angle (`deg` in Setup XY; `0` = extends toward `+X`) |
| `--z-ref <Z_REF>` | value | Default: `stock_top` | Vertical Z datum reference (`stock_top`, `stock_bottom`, `wcs_origin`) |
| `--z-offset <Z_OFFSET>` | value | Default: `0` | Signed Z offset from `z_ref` (`mm`) |
| `--strap-length <STRAP_LENGTH>` | value | Default: `45` | Strap length (`mm`) |
| `--strap-width <STRAP_WIDTH>` | value | Default: `16` | Strap width (`mm`) |
| `--strap-height <STRAP_HEIGHT>` | value | Default: `10` | Strap thickness/height (`mm`) |
| `--nose-overhang <NOSE_OVERHANG>` | value | Default: `6` | Nose overlap onto stock edge (`mm`) |
| `--stud-diameter <STUD_DIAMETER>` | value | Default: `8` | T-slot stud/bolt diameter (`mm`) |
| `--stud-height <STUD_HEIGHT>` | value | Default: `12` | Stud/nut height protruding above top of strap (`mm`) |
| `--clearance <CLEARANCE>` | value | Default: `1` | Safety clearance margin halo (`mm`) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-workholding-add-spoilboard"></a>
##### `chipcutter workholding add-spoilboard`

Add a sacrificial MDF / tooling-plate spoilboard beneath a Setup's stock

```bash
chipcutter workholding add-spoilboard [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--setup <SETUP>` | value | — | Target Setup (0-based index, ID, or name; defaults to Setup 0) |
| `--name <NAME>` | value | — | Optional display name for the spoilboard |
| `--z-ref <Z_REF>` | value | Default: `stock_bottom` | Top surface Z datum reference (`stock_bottom` default, `stock_top`, `wcs_origin`) |
| `--z-offset <Z_OFFSET>` | value | Default: `0` | Signed Z offset from `z_ref` (`mm`) |
| `--thickness <THICKNESS>` | value | Default: `18` | Spoilboard thickness (`mm`) |
| `--margin-xy <MARGIN_XY>` | value | Default: `25` | XY overhang beyond stock footprint (`mm`) |
| `--allowed-overcut <ALLOWED_OVERCUT>` | value | Default: `0.5` | Permitted sacrificial through-cut depth into spoilboard (`mm`) |
| `--clearance <CLEARANCE>` | value | Default: `0.5` | Safety clearance margin halo (`mm`) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-workholding-add-plate"></a>
##### `chipcutter workholding add-plate`

Add a parametric modular fixture plate (SMW metric/imperial/micro or custom grid) to a Setup

```bash
chipcutter workholding add-plate [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--preset <PRESET>` | value | Default: `smw-20mm` | Catalog preset (`smw-20mm`, `smw-carvera-air-20mm`, `smw-half-inch`, `smw-1in`, `smw-10mm`, `custom`) |
| `--pitch <PITCH>` | value | — | Optional grid pitch override (`mm`) |
| `--size <SIZE>` | value | — | Optional slab XY dimensions `WxD` (or `W,D`) in `mm` |
| `--thickness <THICKNESS>` | value | — | Optional slab thickness override (`mm`) |
| `--pattern <PATTERN>` | value | — | Optional grid hole pattern (`checkerboard`, `combined`, `rows`, `staggered-combined`, `staggered-rows`) |
| `--origin-xy <ORIGIN_XY>` | value | — | Optional plate grid `(0, 0)` origin offset `X,Y` in Setup WCS (`mm`) |
| `--z-ref <Z_REF>` | value | Default: `stock-bottom` | Top surface Z datum reference (`stock-bottom`, `stock-top`, `wcs-origin`) |
| `--z-offset <Z_OFFSET>` | value | Default: `0` | Signed Z offset from `z_ref` (`mm`) |
| `--name <NAME>` | value | — | Optional display name for the fixture plate |
| `--clearance <CLEARANCE>` | value | Default: `1` | Safety clearance margin halo (`mm`) |
| `--setup <SETUP>` | value | — | Target Setup (0-based index, ID, or name; defaults to Setup 0) |
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-workholding-add-pin"></a>
##### `chipcutter workholding add-pin`

Add a grid-snapped locating dowel pin to an existing modular fixture plate

```bash
chipcutter workholding add-pin [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--fixture <FIXTURE>` | required, value | — | Target FixturePlate fixture ID, name, or 0-based index |
| `--grid <GRID>` | required, value | — | Integer plate grid coordinate `col,row` (negative values supported, e.g. `-2,1`) |
| `--diameter <DIAMETER>` | value | — | Optional nominal dowel pin diameter (`mm`; defaults to plate's dowel hole diameter) |
| `--protrusion <PROTRUSION>` | value | — | Optional pin Z protrusion height above plate top (`mm`; defaults to `6.0` mm, or `4.0` mm for 10 mm micro plates) |
| `--name <NAME>` | value | — | Optional display name for the dowel pin |
| `--reference-datum` | flag | — | Mark this pin as the fixture plate's primary reference datum pin |
| `--snap` | flag | — | Snap `col,row` to the nearest valid in-bounds reamed-dowel hole if needed |
| `--setup <SETUP>` | value | — | Target Setup (0-based index, ID, or name; defaults to Setup 0) |
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-workholding-edit-pin"></a>
##### `chipcutter workholding edit-pin`

Edit an existing locating dowel pin on a modular fixture plate

```bash
chipcutter workholding edit-pin [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--fixture <FIXTURE>` | required, value | — | Target FixturePlate fixture ID, name, or 0-based index |
| `--pin <PIN>` | required, value | — | Target dowel pin ID, name, or 0-based index on the plate |
| `--grid <GRID>` | value | — | Updated integer plate grid coordinate `col,row` (negative values supported, e.g. `-2,1`) |
| `--diameter <DIAMETER>` | value | — | Updated nominal dowel pin diameter (`mm`) |
| `--protrusion <PROTRUSION>` | value | — | Updated pin Z protrusion height above plate top (`mm`) |
| `--name <NAME>` | value | — | Updated display name for the dowel pin |
| `--reference-datum <REFERENCE_DATUM>` | value | Values: `true`, `false` | Set or clear whether this pin is the fixture plate's primary reference datum (`true` or `false`) |
| `--snap` | flag | — | Snap `col,row` to the nearest valid in-bounds reamed-dowel hole if needed |
| `--setup <SETUP>` | value | — | Target Setup (0-based index, ID, or name; defaults to Setup 0) |
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-workholding-add-plate-clamp"></a>
##### `chipcutter workholding add-plate-clamp`

Add a grid-snapped low-profile bolt-down clamp to an existing modular fixture plate

```bash
chipcutter workholding add-plate-clamp [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--fixture <FIXTURE>` | required, value | — | Target FixturePlate fixture ID, name, or 0-based index |
| `--grid <GRID>` | required, value | — | Integer plate grid coordinate `col,row` for the clamp mounting bolt |
| `--yaw <YAW>` | value | Default: `0` | Orientation yaw angle (`deg` in Setup XY; `0` = nose extends toward `+X`) |
| `--z-ref <Z_REF>` | value | Default: `stock-top` | Vertical Z datum reference for the clamp strap underside (`stock-top`, `stock-bottom`, `wcs-origin`) |
| `--z-offset <Z_OFFSET>` | value | Default: `0` | Signed Z offset from `z_ref` (`mm`) |
| `--strap <STRAP>` | value | — | Optional strap dimensions `LxWxH` (or `L,W,H`) in `mm` |
| `--nose <NOSE>` | value | — | Optional nose overhang forward from bolt center (`mm`) |
| `--name <NAME>` | value | — | Optional display name for the bolt-down clamp |
| `--snap` | flag | — | Snap `col,row` to the nearest valid in-bounds threaded hole if needed |
| `--setup <SETUP>` | value | — | Target Setup (0-based index, ID, or name; defaults to Setup 0) |
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-workholding-edit-plate-clamp"></a>
##### `chipcutter workholding edit-plate-clamp`

Edit an existing bolt-down clamp on a modular fixture plate

```bash
chipcutter workholding edit-plate-clamp [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--fixture <FIXTURE>` | required, value | — | Target FixturePlate fixture ID, name, or 0-based index |
| `--clamp <CLAMP>` | required, value | — | Target bolt-down clamp ID, name, or 0-based index on the plate |
| `--grid <GRID>` | value | — | Updated integer plate grid coordinate `col,row` for the clamp mounting bolt |
| `--yaw <YAW>` | value | — | Updated orientation yaw angle (`deg` in Setup XY; `0` = nose extends toward `+X`) |
| `--z-ref <Z_REF>` | value | — | Updated vertical Z datum reference for the clamp strap underside (`stock-top`, `stock-bottom`, `wcs-origin`) |
| `--z-offset <Z_OFFSET>` | value | — | Updated signed Z offset from `z_ref` (`mm`) |
| `--strap <STRAP>` | value | — | Updated strap dimensions `LxWxH` (or `L,W,H`) in `mm` |
| `--nose <NOSE>` | value | — | Updated nose overhang forward from bolt center (`mm`) |
| `--name <NAME>` | value | — | Updated display name for the bolt-down clamp |
| `--snap` | flag | — | Snap `col,row` to the nearest valid in-bounds threaded hole if needed |
| `--setup <SETUP>` | value | — | Target Setup (0-based index, ID, or name; defaults to Setup 0) |
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-workholding-add-rotary"></a>
##### `chipcutter workholding add-rotary`

Add a built-in 4th-axis rotary module fixture (headstock, 3-jaw/4-jaw chuck, optional tailstock & base plate) to a Setup

```bash
chipcutter workholding add-rotary [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--setup <SETUP>` | value | — | Target Setup (0-based index, ID, or name; defaults to Setup 0) |
| `--name <NAME>` | value | — | Optional display name for the 4th-axis rotary module fixture |
| `--preset <PRESET>` | value | Default: `carvera-air` | Built-in rotary module preset (`carvera-air`, `makera-z1`, `custom`) |
| `--chuck <CHUCK>` | value | — | Chuck type (`3-jaw` or `4-jaw`; defaults to the preset's chuck kind) |
| `--jaws <JAWS>` | value | — | Stepped jaw orientation (`forward` or `reverse`; defaults to the preset's orientation) |
| `--axis <AXIS>` | value | — | Rotary centerline axis (`x`, `y`, `z`; defaults to Setup rotary axis if enabled, else `x`) |
| `--chuck-end <CHUCK_END>` | value | — | Chuck side along rotary axis (`negative` or `positive`; defaults to Setup rotary side) |
| `--tailstock` | flag | — | Include opposite-end live-center tailstock (overrides preset default) |
| `--no-tailstock` | flag | — | Omit opposite-end live-center tailstock (overrides preset default) |
| `--base-plate` | flag | — | Include mounting base plate underneath headstock/tailstock (overrides preset default) |
| `--no-base-plate` | flag | — | Omit mounting base plate (overrides preset default) |
| `--clearance <CLEARANCE>` | value | Default: `1` | Safety clearance margin halo (`mm`) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-workholding-add-model"></a>
##### `chipcutter workholding add-model`

Attach an imported 3D fixture model (STEP/STL/OBJ/3MF) to a Setup as an `ImportedModel` fixture

```bash
chipcutter workholding add-model [OPTIONS] <PROJECT> <MODEL>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |
| `<MODEL>` | required | — | Path to fixture 3D CAD (`.step`/`.stp`) or mesh (`.stl`/`.obj`/`.3mf`) model file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--setup <SETUP>` | value | — | Target Setup (0-based index, ID, or name; defaults to Setup 0) |
| `--name <NAME>` | value | — | Optional display name for the fixture body |
| `--model-id <MODEL_ID>` | value | — | Optional explicit `ModelEntry` ID for the imported fixture CAD model |
| `--mesh-units <MESH_UNITS>` | value | Default: `auto` | Mesh unit override (`auto`, `mm`, `in`, `cm`, `m`, `ft`, `um`) |
| `--offset <OFFSET>` | value | — | Setup WCS translation offset `x,y,z` (`mm` or expressions) |
| `--rotate <ROTATE>` | value | — | Euler XYZ rotation `rx,ry,rz` (`deg`) |
| `--clearance <CLEARANCE>` | value | Default: `1` | Safety clearance margin halo (`mm`) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-workholding-edit"></a>
##### `chipcutter workholding edit`

Edit an existing Setup fixture's name, enabled state, clearance, pose, or archetype fields

```bash
chipcutter workholding edit [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--id <ID>` | required, value | — | Target fixture ID, name, or 0-based index to edit |
| `--setup <SETUP>` | value | — | Target Setup (0-based index, ID, or name; defaults to Setup 0) |
| `--name <NAME>` | value | — | Optional new display name for the fixture |
| `--enabled <ENABLED>` | value | Values: `true`, `false` | Enable or disable the fixture (`true` or `false`) |
| `--clearance <CLEARANCE>` | value | — | Safety clearance margin halo (`mm`) |
| `--allowed-overcut <ALLOWED_OVERCUT>` | value | — | Permitted sacrificial overcut depth (`mm`) |
| `--offset <OFFSET>` | value | — | Optional pose offset (`x,y,z` for `ImportedModel`/`BoxKeepOut`, or `x,y` for `ToeClamp`/`VBlock`/`SetupBlock123`/`FixturePlate`/`CylinderKeepOut`) |
| `--rotate <ROTATE>` | value | — | Optional Euler XYZ rotation `rx,ry,rz` (`deg`) for `ImportedModel` fixtures |
| `--yaw <YAW>` | value | — | Optional planar yaw rotation (`deg`) for `ToeClamp`, `BoxKeepOut`, or `SetupBlock123` |
| `--z-ref <Z_REF>` | value | — | Optional Z datum reference (`stock_top`, `stock_bottom`, `wcs_origin`) |
| `--z-offset <Z_OFFSET>` | value | — | Optional signed Z offset from Z datum (`mm`) |
| `--kind-json <KIND_JSON>` | value | — | Optional partial or full `FixtureKind` JSON patch (inline or `@file.json`) |
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-workholding-duplicate"></a>
##### `chipcutter workholding duplicate`

Duplicate an existing Setup fixture immediately below it with a collision-free ID and spatial offset

```bash
chipcutter workholding duplicate [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--id <ID>` | required, value | — | Source fixture ID, name, or 0-based index to duplicate |
| `--setup <SETUP>` | value | — | Target Setup (0-based index, ID, or name; defaults to Setup 0) |
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-workholding-reorder"></a>
##### `chipcutter workholding reorder`

Reorder a Setup fixture to a destination 0-based index

```bash
chipcutter workholding reorder [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--id <ID>` | required, value | — | Target fixture ID, name, or 0-based index to move |
| `--to <TO>` | required, value | — | Destination 0-based index within the Setup's fixture list |
| `--setup <SETUP>` | value | — | Target Setup (0-based index, ID, or name; defaults to Setup 0) |
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-workholding-set-auto-avoid"></a>
##### `chipcutter workholding set-auto-avoid`

Enable or disable automatic rapid-lift fixture avoidance on a Setup

```bash
chipcutter workholding set-auto-avoid [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--enabled <ENABLED>` | required, value | Values: `true`, `false` | Enable or disable automatic rapid-lift fixture avoidance on the Setup (`true` or `false`) |
| `--setup <SETUP>` | value | — | Target Setup (0-based index, ID, or name; defaults to Setup 0) |
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-workholding-remove"></a>
##### `chipcutter workholding remove`

Remove a configured fixture (or a single pin/clamp via `--hardware-id`) from a Setup

```bash
chipcutter workholding remove [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--setup <SETUP>` | value | — | Target Setup (0-based index, ID, or name; defaults to Setup 0) |
| `--id <ID>` | required, value | — | Fixture ID, name, or 0-based index to remove (or parent `FixturePlate` when `--hardware-id` is set) |
| `--hardware-id <HARDWARE_ID>` | value | — | Optional dowel pin or plate clamp ID to remove from a `FixturePlate` instead of removing the whole fixture |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-workholding-flip-jig"></a>
##### `chipcutter workholding flip-jig`

Generate symmetric two-sided dowel-pin registration holes, Op-1 pin drilling, spoilboard setup, and paired 180° Op-2 flip setup

```bash
chipcutter workholding flip-jig [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--setup <SETUP>` | value | — | Target Setup 1 (0-based index, ID, or name; defaults to Setup 0) |
| `--axis <AXIS>` | value | Default: `x` | Flip axis (`x` = front-to-back around Y center, `y` = left-to-right around X center) |
| `--pin-dia <PIN_DIA>` | value | Default: `6` | Nominal dowel pin diameter (`mm`) |
| `--pin-clearance <PIN_CLEARANCE>` | value | Default: `0.02` | Pin fit clearance added to hole diameter (`mm`) |
| `--count <COUNT>` | value | Default: `2` | Number of symmetric registration pins (`2` on flip centerline or `4` mirrored pairs) |
| `--poka-yoke <POKA_YOKE>` | value | Default: `0` | Optional asymmetric poka-yoke shift along the flip axis (`mm`) |
| `--edge-margin <EDGE_MARGIN>` | value | Default: `6` | Minimum clearance outside the target part silhouette (`mm`) |
| `--stock-depth <STOCK_DEPTH>` | value | Default: `0` | Stock pin hole depth (`0` = through-stock, `> 0` = blind depth in `mm`) |
| `--spoilboard-depth <SPOILBOARD_DEPTH>` | value | Default: `10` | Mating spoilboard dowel hole depth (`mm`) |
| `--pin-protrusion <PIN_PROTRUSION>` | value | Default: `6` | Dowel pin Z protrusion above spoilboard for Op-2 fixture collision guard (`mm`) |
| `--no-spoilboard` | flag | — | Omit the companion Spoilboard Dowel Holes setup |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-workholding-plate-flip-wizard"></a>
##### `chipcutter workholding plate-flip-wizard`

Run the Vise-to-Fixture-Plate Dowel Flip Wizard (Setup 0 vise dowel prep, Setup 1 plate + pins/clamps/probed WCS, and 180°-flipped Setup 2)

```bash
chipcutter workholding plate-flip-wizard [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--preset <PRESET>` | value | Default: `smw-20mm` | Catalog preset (`smw-20mm`, `smw-carvera-air-20mm`, `smw-half-inch`, `smw-1in`, `smw-10mm`, `custom`) |
| `--pitch <PITCH>` | value | — | Optional grid pitch override (`mm`) |
| `--size <SIZE>` | value | — | Optional slab XY dimensions `WxD` (or `W,D`) in `mm` |
| `--thickness <THICKNESS>` | value | — | Optional slab thickness override (`mm`) |
| `--pattern <PATTERN>` | value | — | Optional grid hole pattern (`checkerboard`, `combined`, `rows`, `staggered-combined`, `staggered-rows`) |
| `--flip-axis <FLIP_AXIS>` | value | Default: `x` | Flip axis (`x` = front-to-back, `y` = left-to-right) |
| `--pin-count <PIN_COUNT>` | value | Default: `2` | Number of symmetric flip-invariant dowel pins (`2` or `4`) |
| `--pin-dia <PIN_DIA>` | value | — | Optional nominal dowel pin diameter (`mm`; defaults to plate's dowel diameter) |
| `--pin-protrusion <PIN_PROTRUSION>` | value | — | Optional pin Z protrusion above fixture plate (`mm`) |
| `--pin-depth <PIN_DEPTH>` | value | — | Optional dowel bore depth into stock (`mm`, must be >= pin_protrusion + 0.5) |
| `--clamp-count <CLAMP_COUNT>` | value | Default: `2` | Number of low-profile bolt-down clamps (`0`, `2`, or `4`) |
| `--include-vise-prep <INCLUDE_VISE_PREP>` | value | Values: `true`, `false`<br>Arity: `0..=1` | Include Setup 0 (Vise Dowel-Prep) for rough / bandsaw-cut stock (`true`/`false`) |
| `--probed-pin-wcs <PROBED_PIN_WCS>` | value | Values: `true`, `false`<br>Arity: `0..=1` | Anchor Setup 1 & Setup 2 WCS directly to Pin 1 (`true`/`false`) |
| `--z-datum <Z_DATUM>` | value | — | Z zero plane when `--probed-pin-wcs` is enabled (`stock-top`, `plate-top`, `pin-top`, `stock-bottom`) |
| `--localized-facing <LOCALIZED_FACING>` | value | Values: `true`, `false`<br>Arity: `0..=1` | Generate a Setup 1 localized facing window clear of pins & clamps (`true`/`false`) |
| `--perimeter-tabs <PERIMETER_TABS>` | value | Values: `true`, `false`<br>Arity: `0..=1` | Generate a Setup 1 tabbed perimeter contour (`true`/`false`) |
| `--emit-probe-macro <EMIT_PROBE_MACRO>` | value | Values: `true`, `false`<br>Arity: `0..=1` | Emit opt-in G-code probing macro block for Pin 1 on Setup 1 & Setup 2 |
| `--setup <SETUP>` | value | — | Target Setup 1 (0-based index, ID, or name; defaults to Setup 0) |
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-workholding-soft-jaws"></a>
##### `chipcutter workholding soft-jaws`

Generate contoured CNC-machinable soft-jaw Setup and/or watertight 3D-printable `.stl` soft jaws

```bash
chipcutter workholding soft-jaws [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path when `--add-setup` is set (overwrites `project` if omitted) |
| `--setup <SETUP>` | value | — | Source Setup (0-based index, ID, or name; defaults to Setup 0) |
| `--axis <AXIS>` | value | Default: `y` | Vise clamping axis (`y` = front/rear jaws default, `x` = left/right jaws) |
| `--jaw-width <JAW_WIDTH>` | value | Default: `100` | Soft jaw width (`mm`) |
| `--jaw-depth <JAW_DEPTH>` | value | Default: `25` | Soft jaw plate depth/thickness (`mm`) |
| `--jaw-height <JAW_HEIGHT>` | value | Default: `38` | Total vertical soft jaw blank height (`mm`) |
| `--jaw-gap <JAW_GAP>` | value | Default: `6` | Closed spacer gap between fixed & movable jaws (`mm`) |
| `--grip-depth <GRIP_DEPTH>` | value | Default: `4` | Vertical pocket grip depth cut into top of soft jaws (`mm`) |
| `--clearance <CLEARANCE>` | value | Default: `0.05` | Radial slip-fit clearance around target part silhouette (`mm`) |
| `--corner-relief <CORNER_RELIEF>` | value | Default: `1.5` | Internal sharp-corner dogbone relief radius (`mm`, `0` disables) |
| `--bolt-pattern <BOLT_PATTERN>` | value | Default: `milo4` | Mounting bolt counterbore pattern (`none`, `kurt6`, `milo4`, `carvera`, `inception-low-profile`) |
| `--z-band-bottom <Z_BAND_BOTTOM>` | value | Default: `0` | Vertical Z-band bottom offset from model bottom when extracting part silhouette (`mm`) |
| `--add-setup` | flag | — | Append a ready-to-generate CNC soft-jaw machining Setup + Sketch to the project |
| `--export-stl-dir <EXPORT_STL_DIR>` | value | — | Export watertight 3D-printable `fixed_jaw.stl` and `movable_jaw.stl` to this directory |
| `--json` | flag | — | Emit structured JSON output to stdout |

---

### Category: Analysis & Import

CAD/mesh/vector inspection, exact f64 B-Rep metrology, cutter reach & min-radius analysis, cutting-physics advisor, and 3D/2D model import.

<a id="cmd-inspect"></a>
#### `chipcutter inspect`

Inspect a 3D STEP (`.step`/`.stp`), Triangle Mesh (`.stl`/`.obj`/`.3mf`), or 2D Vector (`.dxf`/`.svg`) file (`--topology`, `--expand`)

```bash
chipcutter inspect [OPTIONS] <PATH>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PATH>` | required | — | Path to `.step`, `.stp`, `.stl`, `.obj`, `.3mf`, `.dxf`, `.svg`, or `.chip.toml`/`.chipz` file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--units <UNITS>` | value | Default: `mm` | Display unit for dimensions (`mm` or `in`) |
| `--mesh-units <MESH_UNITS>` | value | Default: `auto` | Optional mesh unit override (`auto`, `mm`, `in`, `cm`, `m`, `ft`, `um`) for `.stl`/`.obj`/`.3mf` |
| `--svg-dpi <SVG_DPI>` | value | Default: `96` | SVG unitless pixel DPI (`96` CSS/Inkscape, `72` Illustrator, `90` legacy Inkscape) |
| `--join-tol <JOIN_TOL>` | value | Default: `0.05` | Endpoint gap-healing join tolerance in millimeters (`0.0` disables gap healing) |
| `--topology` | flag | — | Include per-face B-Rep topology details (surface kind, area, outward normals, inner loops, periodic seam closure) |
| `--expand <EXPAND>` | value | — | Preview assistive B-Rep topology expansion from a seed face (`<mode>:<face_id>`, where `<mode>` is `coplanar`, `tangent_chain`, `coaxial_holes`, `pocket_walls`, or `all`) |
| `--json` | flag | — | Emit structured JSON inspection summary to stdout |

<a id="cmd-measure"></a>
#### `chipcutter measure`

Exact `f64` B-Rep/WCS measurement, Setup layout clearances (`--setup-clearances`), and simulated stock caliper (`--simulated-stock`)

```bash
chipcutter measure [OPTIONS] <TARGET>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<TARGET>` | required | — | Path to a 3D CAD/mesh model (`.step`/`.stp`/`.stl`/`.obj`/`.3mf`) or `.chip.toml`/`.chipz` project |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--setup <SETUP_FILTER>` | value | — | Optional Setup filter when measuring a `.chip.toml`/`.chipz` project (Setup ID, name, or 0-based index) |
| `--bore <BORE>` | value | — | Inspect a single cylindrical bore by B-Rep face ID (`--bore <face_id>`) |
| `--bores <BORES>` | value | — | Measure center-to-center pitch and wall thickness between two bores (`--bores <id_a,id_b>`) |
| `--face <FACE>` | value | — | Inspect a single B-Rep face (planar or cylindrical) by face ID (`--face <face_id>`) |
| `--faces <FACES>` | value | — | Measure gap, dihedral angle, or distance between two B-Rep faces (`--faces <id_a,id_b>`) |
| `--edge <EDGE>` | value | — | Inspect a single B-Rep edge (line length or circular arc radius/diameter) by edge ID (`--edge <edge_id>`) |
| `--edges <EDGES>` | value | — | Measure 3D/XY distance and delta between two B-Rep edges (`--edges <id_a,id_b>`) |
| `--vertex <VERTEX>` | value | — | Inspect a single welded B-Rep vertex WCS coordinate (`--vertex <vertex_idx>`) |
| `--vertices <VERTICES>` | value | — | Measure exact 3D/XY distance and delta between two welded B-Rep vertices (`--vertices <idx_a,idx_b>`) |
| `--sketch-pair <SKETCH_PAIR>` | value | — | Measure 3D/XY distance between two entities in a 2D Sketch Layer (`--sketch-pair <sketch>:<a,b>`) |
| `--mesh-point <MESH_POINT>` | value | — | Inspect a 3D mesh/world surface coordinate (`--mesh-point <x,y,z>`) |
| `--entities` | flag | — | List measurable B-Rep faces, grouped cylindrical holes, and edge counts |
| `--setup-clearances` | flag | — | Measure Setup part-to-part/pattern/nesting gaps, stock border margins, and workholding seating & clearances |
| `--simulated-stock` | flag | — | Probe simulated stock after running Setup simulation (requires one of `--stock-point`, `--stock-ray`, `--verify-tabs`, `--groove-section`, or `--rotary-u-zone`) |
| `--stock-point <STOCK_POINT>` | value | — | Post-simulation point surface probe in Setup WCS (`x,y,z`, used with `--simulated-stock`) |
| `--stock-ray <STOCK_RAY>` | value | — | Post-simulation 3D caliper ray `ox,oy,oz,dx,dy,dz` in Setup WCS (used with `--simulated-stock`) |
| `--verify-tabs` | flag | — | Verify uncut holding-tab bridge heights against adjacent cut kerfs (used with `--simulated-stock`) |
| `--groove-section <GROOVE_SECTION>` | value | — | Measure groove cross-section width & depth `x0,y0,x1,y1,z_ref` in Setup WCS (used with `--simulated-stock`) |
| `--rotary-u-zone <ROTARY_U_ZONES>` | repeatable | — | Compare rotary stock radius and target deviation across axial interval `u_min,u_max` (repeatable, used with `--simulated-stock`) |
| `--engine <ENGINE>` | value | — | Optional simulation engine override for `--simulated-stock` (`heightmap` or `tri-dexel`; auto-selected if omitted) |
| `--resolution <RESOLUTION>` | value | Default: `standard` | Simulation resolution for `--simulated-stock` (`standard`, `fine`, `ultra`) |
| `--backend <BACKEND>` | value | Default: `cpu` | Simulation compute backend for `--simulated-stock` (`cpu`, `gpu`, or `auto`) |
| `--initial-stock-from-part` | flag | — | Initialize simulated stock directly from the target part solid (for secondary finishing/undercut passes) |
| `--tolerance <TOLERANCE>` | value | Default: `0.05` | Tolerance band in millimeters for rotary U-zone pass ratio (used with `--simulated-stock --rotary-u-zone`) |
| `--require-existing-sim` | flag | — | Require a pre-existing simulation result instead of running simulation on-demand (returns `unsimulated-setup`) |
| `--units <UNITS>` | value | Default: `mm` | Display units for human-readable output (`mm` or `in`) |
| `--json` | flag | — | Emit structured JSON measurement report to stdout |

<a id="cmd-reach"></a>
#### `chipcutter reach`

Analyze minimum internal corner radii, blocked slots/holes, and flute/stickout reach against a cutter

```bash
chipcutter reach [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file (or `.chipz` bundle) |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--setup <SETUP_FILTER>` | value | — | Optional Setup filter (Setup ID, Setup name, or 0-based index; defaults to first Setup) |
| `--tool <TOOL_FILTER>` | value | — | Tool ID, tool number (`1` or `T1`), or tool name to evaluate |
| `--op <OP_FILTER>` | value | — | Operation ID or name whose assigned tool should be evaluated |
| `--json` | flag | — | Emit structured JSON reach analysis report to stdout |

<a id="cmd-advisor"></a>
#### `chipcutter advisor`

Cutting-physics machinability advisor (`check`, `fix`)

```bash
chipcutter advisor <COMMAND>
```

| Subcommand | Summary |
|---|---|
| [`check`](#cmd-advisor-check) | Evaluate cutting physics (spindle load, MRR, deflection, chip thinning, helical hazards) |
| [`fix`](#cmd-advisor-fix) | Apply recommended MachinabilityFix actions and write the updated `.chip.toml` |

<a id="cmd-advisor-check"></a>
##### `chipcutter advisor check`

Evaluate cutting physics (spindle load, MRR, deflection, chip thinning, helical hazards)

```bash
chipcutter advisor check [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file (or `.chipz` bundle) |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--machine <MACHINE>` | value | — | Optional target machine ID or `.machine.toml` path override |
| `--setup <SETUP_FILTER>` | value | — | Optional Setup filter (Setup ID, Setup name, or 0-based index) |
| `--op <OP_FILTER>` | value | — | Optional Operation filter (Operation ID or Operation name) |
| `--strict` | flag | — | Exit non-zero if any Critical machinability finding is detected |
| `--json` | flag | — | Emit structured JSON `ProjectMachinabilityReport` to stdout |

<a id="cmd-advisor-fix"></a>
##### `chipcutter advisor fix`

Apply recommended MachinabilityFix actions and write the updated `.chip.toml`

```bash
chipcutter advisor fix [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file (or `.chipz` bundle when `-o` is specified) |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--machine <MACHINE>` | value | — | Optional target machine ID or `.machine.toml` path override |
| `--setup <SETUP_FILTER>` | value | — | Optional Setup filter (Setup ID, Setup name, or 0-based index) |
| `--op <OP_FILTER>` | value | — | Optional Operation filter (Operation ID or Operation name) |
| `--all` | flag | — | Apply all recommended fixes across matching operations (including Warning/Info findings) |
| `-o`, `--output <OUTPUT>` | value | — | Output `.chip.toml` path (overwrites `project` in-place if omitted) |
| `--json` | flag | — | Emit structured JSON fix summary to stdout |

<a id="cmd-import-mesh"></a>
#### `chipcutter import-mesh`

Import a 3D triangle mesh (`.stl`, `.obj`, or `.3mf`) into a new `schema_version = 3` `.chip.toml` project

```bash
chipcutter import-mesh [OPTIONS] <INPUT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<INPUT>` | required | — | Input `.stl`, `.obj`, or `.3mf` mesh file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `-o`, `--output <OUTPUT>` | required, value | — | Destination `.chip.toml` project file |
| `--mesh-units <MESH_UNITS>` | value | Default: `auto` | Mesh unit override (`auto`, `mm`, `in`, `cm`, `m`, `ft`, `um`) |
| `--rot-x <ROT_X>` | value | Default: `0` | Rotate imported mesh around X axis (degrees) |
| `--rot-y <ROT_Y>` | value | Default: `0` | Rotate imported mesh around Y axis (degrees) |
| `--rot-z <ROT_Z>` | value | Default: `0` | Rotate imported mesh around Z axis (degrees) |
| `--scale <SCALE>` | value | Default: `1` | Uniform scale factor applied to imported mesh (`1.0` default) |
| `--y-up-to-z-up` | flag | — | Convert Y-up mesh to Z-up (`+90°` around X) |
| `--center-xy` | flag | — | Center transformed mesh XY bounds on `(0, 0)` |
| `--drop-z0` | flag | — | Drop bottom of transformed mesh to `Z = 0` |

<a id="cmd-transform-model"></a>
#### `chipcutter transform-model`

Non-destructively rotate, scale, or translate the primary 3D model (STEP or STL/OBJ/3MF) in a `.chip.toml` project

```bash
chipcutter transform-model [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--model <MODEL>` | value | — | Optional target model ID to transform (defaults to the project's primary part model when omitted) |
| `--setup <SETUP>` | value | — | Optional target Setup (0-based index, ID, or name). When set, updates that Setup's rigid `Setup.model_transform` instead of the project-wide `ModelEntry.transform` |
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--rot-x <ROT_X>` | value | — | Set X rotation angle (degrees) |
| `--rot-y <ROT_Y>` | value | — | Set Y rotation angle (degrees) |
| `--rot-z <ROT_Z>` | value | — | Set Z rotation angle (degrees) |
| `--scale <SCALE>` | value | — | Set uniform scale factor across X, Y, and Z |
| `--scale-x <SCALE_X>` | value | — | Set X scale factor |
| `--scale-y <SCALE_Y>` | value | — | Set Y scale factor |
| `--scale-z <SCALE_Z>` | value | — | Set Z scale factor |
| `--fit-size-x <FIT_SIZE_X>` | value | — | Uniformly scale so transformed X span equals `<mm>` |
| `--fit-size-y <FIT_SIZE_Y>` | value | — | Uniformly scale so transformed Y span equals `<mm>` |
| `--fit-size-z <FIT_SIZE_Z>` | value | — | Uniformly scale so transformed Z span equals `<mm>` |
| `--move-x <MOVE_X>` | value | — | Set X translation (`mm`) |
| `--move-y <MOVE_Y>` | value | — | Set Y translation (`mm`) |
| `--move-z <MOVE_Z>` | value | — | Set Z translation (`mm`) |
| `--y-up-to-z-up` | flag | — | Apply `+90° X` (`Y-Up -> Z-Up`) world rotation around model center |
| `--mirror-x` | flag | — | Mirror model geometry across the YZ plane (`x -> -x`) while preserving outward surface normals |
| `--center-xy` | flag | — | Center transformed XY bounds on `(0, 0)` |
| `--drop-z0` | flag | — | Drop bottom (`min Z`) to `Z = 0` |
| `--align-top-z0` | flag | — | Align top (`max Z`) to `Z = 0` |
| `--reset` | flag | — | Reset transform to identity before applying any other flags |

<a id="cmd-import-2d"></a>
#### `chipcutter import-2d`

Import a 2D `.dxf` or `.svg` vector file into a new Pure-2D `.chip.toml` job (or append to `--project`)

```bash
chipcutter import-2d [OPTIONS] <INPUT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<INPUT>` | required | — | Input `.dxf` or `.svg` vector file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `-o`, `--output <OUTPUT>` | required, value | — | Destination `.chip.toml` project file |
| `--project <EXISTING_PROJECT>` | value | — | Optional existing `.chip.toml` project to append the `SketchLayer` onto |
| `--units <UNITS>` | value | Default: `auto` | Vector unit override (`auto`, `auto_in`, `mm`, `in`, `cm`) |
| `--svg-dpi <SVG_DPI>` | value | Default: `96` | SVG unitless pixel DPI (`96` CSS/Inkscape, `72` Illustrator, `90` legacy Inkscape) |
| `--join-tol <JOIN_TOL>` | value | Default: `0.05` | Endpoint gap-healing join tolerance in millimeters (`0.05` default) |
| `--thickness <SHEET_THICKNESS_MM>` | value | Default: `6` | Sheet Z thickness (`mm`) when initializing a new Pure-2D project |

---

### Category: Pipeline

Parallel DAG toolpath generation, CL-data export, project & strict-physics validation, Heightmap/Tri-Dexel/Cylindrical 6-rule simulation, and verified G-code posting.

<a id="cmd-generate"></a>
#### `chipcutter generate`

Generate toolpaths in parallel and optionally emit structured CL-data JSON (`--emit-cl`)

```bash
chipcutter generate [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file (or `.chipz` bundle) |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--setup <SETUP_FILTER>` | value | — | Optional Setup filter (Setup ID, Setup name, or 0-based index) |
| `--op <OP_FILTER>` | value | — | Optional Operation filter (Operation ID or Operation name) |
| `--emit-cl <EMIT_CL>` | value | — | Optional output path to write a structured JSON CL-data bundle of generated toolpaths |
| `--json` | flag | — | Emit structured JSON generation summary (and structured error payload on failure) to stdout |

<a id="cmd-validate"></a>
#### `chipcutter validate`

Validate a `.chip.toml` project's STEP hashes, tools, Setups, WCS, selections, Z heights, and machine limits

```bash
chipcutter validate [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file (or `.chipz` bundle) |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--generate` | flag | — | Also generate all enabled 2.5D toolpaths in parallel and verify non-empty CL-data output |
| `--machine <MACHINE>` | value | — | Optional target machine definition preset ID override for validation (mutually exclusive with `--machine-file`) |
| `--machine-file <MACHINE_FILE>` | value | — | Optional explicit external `.machine.toml` file path override for validation (mutually exclusive with `--machine`) |
| `--physics` | flag | — | Run physics-backed spindle power, MRR, tool deflection, and machinability advisories |
| `--strict-physics` | flag | — | Exit non-zero if any Critical machinability finding is detected (implies `--physics`) |
| `--json` | flag | — | Emit structured JSON validation (and optional physics) report to stdout |

<a id="cmd-simulate"></a>
#### `chipcutter simulate`

Run headless CAM stock removal (Heightmap or Tri-Dexel) & 5-rule crash/gouge + error-volume verification

```bash
chipcutter simulate [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file (or `.chipz` bundle) |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--setup <SETUP_FILTER>` | value | — | Optional Setup filter (Setup ID, Setup name, or 0-based index) |
| `--engine <ENGINE>` | value | — | Optional simulation engine override (`heightmap` fast 2.5D Z-dexel, or `tri-dexel` true 3D volumetric; auto-selected when omitted) |
| `--backend <BACKEND>` | value | Default: `auto` | Simulation compute backend (`auto` GPU with CPU fallback, `gpu`, or `cpu`) |
| `--resolution <RESOLUTION>` | value | Default: `standard` | Simulation resolution (`standard`, `fine`, `ultra`) |
| `--tolerance <TOLERANCE>` | value | Default: `0.05` | Surface deviation pass tolerance band in millimeters for error metrics (`±tolerance`) |
| `--benchmark` | flag | — | Print structured per-stage timing & throughput benchmark summary |
| `--all-setups` | flag | — | Simulate all Setups sequentially with volumetric stock carryover and emit cumulative end-of-job metrology |
| `--smooth-preview` | flag | — | Extract raw vs. crease-preserving smoothed display meshes and verify exact metrology invariance |
| `--surface-finish` | flag | — | Evaluate per-vertex effective cutting speed, rubbing/dwell/spike zones, and theoretical finish roughness |
| `--export-stock-stl <EXPORT_STOCK_STL>` | value | — | Export the final simulated stock mesh as a binary `.stl` file |
| `--probe-ray <PROBE_RAYS>` | repeatable | — | Probe solid stock spans along a WCS ray `ox,oy,oz,dx,dy,dz` (repeatable) |
| `--verify-tabs` | flag | — | Verify uncut holding-tab bridge Z material remains in final stock at every generated tab marker |
| `--initial-stock-from-part` | flag | — | Initialize volumetric `TriDexel` stock from the target part solid (for pre-machined 3D deburring/undercut verification) |
| `--cl-bundle <CL_BUNDLE>` | value | — | Optional path to a pre-generated JSON CL-data bundle (`chipcutter generate --emit-cl`) to simulate directly |
| `--gouge-tol <GOUGE_TOL>` | value | — | Optional target-part gouge verification tolerance in millimeters (defaults to 0.05 mm) |
| `--rotary-u-zone <ROTARY_U_ZONES>` | repeatable | — | Optional cylindrical rotary U-interval `u_min,u_max` for zone surface-quality metrology (repeatable) |
| `--json` | flag | — | Emit structured JSON simulation, backend, timing, and error-volume report to stdout |
| `--report <REPORT>` | value | — | Optional path to write structured JSON simulation & error-volume report |

<a id="cmd-verify-gcode"></a>
#### `chipcutter verify-gcode`

Parse and verify standalone external G-code (`.nc`/`.ngc`/`.tap`/`.gcode`/`.cnc`) via Tri-Dexel volumetric stock simulation and 6-rule crash/gouge detection

```bash
chipcutter verify-gcode [OPTIONS] <FILE>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<FILE>` | required | — | Path to external G-code file (`.nc`, `.ngc`, `.tap`, `.gcode`, `.cnc`) |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--tool <T#=SPEC>` | repeatable | — | Explicit per-tool geometry override `T#=SPEC` (e.g. `T1=flat:6:flute=18:stickout=28`, `T2=tapered-ball:1:taper=5:shank=3.175`, `T3=chamfer:3.175:angle=20:tip=0.1`; repeatable) |
| `--tool-library <TOOL_LIBRARY>` | value | — | Optional `.tools.toml` or Fusion 360 `.json`/`.tools` library used to resolve `T#` numbers |
| `--stock-box <X,Y,Z>` | value | — | Explicit XY-centered rectangular box stock `X,Y,Z[,Z_TOP]` in mm (mutually exclusive with other `--stock-*` flags) |
| `--stock-bounds <MINX,MINY,MINZ,MAXX,MAXY,MAXZ>` | value | — | Explicit WCS axis-aligned stock bounds `MINX,MINY,MINZ,MAXX,MAXY,MAXZ` in mm |
| `--stock-cyl <DIA,LEN>` | value | — | Explicit cylindrical bar stock `DIA,LEN[,AXIS]` in mm (`AXIS`: `x`, `y`, or `z`, default `x`) |
| `--stock-auto` | flag | — | Explicitly request auto-sized stock from header comments or cutting-move bounds (default) |
| `--target <TARGET>` | value | — | Optional reference 3D target CAD/mesh model (`.step`/`.stp`/`.stl`/`.obj`/`.3mf`) for Rule 2 target gouge verification |
| `--machine <MACHINE>` | value | — | Optional target machine definition ID or `.machine.toml` path for envelope, spindle RPM, and feed limit checks |
| `--engine <ENGINE>` | value | Default: `tri-dexel`<br>Values: `tri-dexel`, `heightmap` | Volumetric simulation engine (`tri-dexel` true 3D volumetric default, or `heightmap` fast 2.5D) |
| `--backend <BACKEND>` | value | Default: `auto`<br>Values: `auto`, `gpu`, `cpu` | Simulation compute backend (`auto` GPU with CPU fallback, `gpu`, or `cpu`) |
| `--resolution <RESOLUTION>` | value | Default: `standard`<br>Values: `standard`, `fine`, `ultra` | Simulation voxel/dexel resolution (`standard`, `fine`, `ultra`) |
| `--gouge-tol <MM>` | value | — | Target-part gouge verification tolerance in millimeters (default `0.05` mm) |
| `--rapid-tol <MM>` | value | — | Rapid-into-stock crash tolerance in millimeters (default `0.05` mm) |
| `--arc-ijk <ARC_IJK>` | value | Default: `incremental`<br>Values: `incremental`, `absolute` | Default IJK arc-center interpretation when neither `G91.1` nor `G90.1` is active (`incremental` or `absolute`) |
| `--units-fallback <UNITS_FALLBACK>` | value | Default: `mm`<br>Values: `mm`, `in` | Fallback units when neither `G20` nor `G21` appears before motion (`mm` or `in`) |
| `--export-stock-stl <EXPORT_STOCK_STL>` | value | — | Export the final simulated stock mesh as a binary `.stl` file |
| `--strict` | flag | — | Exit non-zero on any warning (parse warnings, fallback tool warnings, machine warnings, or simulation warnings) |
| `--json` | flag | — | Emit structured JSON backplot & verification report to stdout |
| `--report <REPORT>` | value | — | Optional path to write the structured JSON verification report to disk |

<a id="cmd-build"></a>
#### `chipcutter build`

Generate toolpaths in parallel, verify zero critical crashes/gouges, and post-process G-code (`07-post-processor.md`)

```bash
chipcutter build [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file (or `.chipz` bundle) |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `-o`, `--output-dir <OUTPUT_DIR>` | value | Default: `out` | Output directory for emitted `.nc`/`.ngc` G-code files and `build_summary.json` |
| `--setup <SETUP_FILTER>` | value | — | Optional filter to build only a specific Setup (by Setup name or ID) |
| `--post <POST_OVERRIDE>` | value | — | Optional post-processor preset ID override (e.g. `grbl`, `grblhal_atc`, `linuxcnc`; mutually exclusive with `--post-file`) |
| `--post-file <POST_FILE>` | value | — | Optional explicit external `.post.toml` file path override (mutually exclusive with `--post`) |
| `--backend <BACKEND>` | value | Default: `auto` | Simulation compute backend (`auto` GPU with CPU fallback, `gpu`, or `cpu`) |
| `--allow-warnings` | flag | — | Allow non-critical simulation warnings (critical crashes/gouges still block build!) |
| `--config-dir <CONFIG_DIR>` | value | — | Override user configuration root directory (`<dir>/machines` and `<dir>/posts`) |

---

### Category: Libraries & Profiles

Unified global & project tool libraries, cutting-physics presets, Fusion 360 import, and read-only-protected machine & post-processor profiles.

<a id="cmd-tools"></a>
#### `chipcutter tools`

Tool library CRUD, cutting presets, calculator & Fusion 360 import (`list`, `inspect`, `add`, `edit`, `duplicate`, `remove`, `prune-unused`, `sync-from-machine`, `preset`, `import-fusion`, `calc`, `match-preset`, `materials`)

```bash
chipcutter tools <COMMAND>
```

| Subcommand | Summary |
|---|---|
| [`list`](#cmd-tools-list) | List tools in a project, machine definition, or global user tool library |
| [`inspect`](#cmd-tools-inspect) | Inspect full cutter geometry, stickout, and cutting presets for a tool |
| [`add`](#cmd-tools-add) | Add a new cutting tool (any of the 11 cutter geometries) to a project or global tool library |
| [`edit`](#cmd-tools-edit) | Edit an existing cutting tool's dimensions, stickout, spindle/coolant, or metadata |
| [`duplicate`](#cmd-tools-duplicate) | Duplicate an existing cutting tool with a new ID and tool number |
| [`remove`](#cmd-tools-remove) | Remove a cutting tool from a project (refuses in-use tools unless `--force`) or global library |
| [`prune-unused`](#cmd-tools-prune-unused) | Prune all embedded project tools not referenced by any operation |
| [`sync-from-machine`](#cmd-tools-sync-from-machine) | Sync tools from a machine definition (defaults to project's active machine) into a project |
| [`preset`](#cmd-tools-preset) | Manage per-material cutting presets on a tool (`add`, `delete`) |
| [`add-preset`](#cmd-tools-add-preset) | Add (or replace) a per-material cutting preset on a tool (shorthand for `tools preset add`) |
| [`import-fusion`](#cmd-tools-import-fusion) | Convert a Fusion 360 `.json` or `.tools` (ZIP) library into a native `.tools.toml` file |
| [`calc`](#cmd-tools-calc) | Coupled SFM/RPM/chipload/feed and radial chip-thinning calculator |
| [`match-preset`](#cmd-tools-match-preset) | Match the best cutting preset on a tool for a workpiece material (with family fallback) |
| [`materials`](#cmd-tools-materials) | List the curated built-in workpiece material physics catalog |

<a id="cmd-tools-list"></a>
##### `chipcutter tools list`

List tools in a project, machine definition, or global user tool library

```bash
chipcutter tools list [OPTIONS]
```

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--project <PROJECT>` | value | — | Optional `.chip.toml` or `.chipz` project providing the tool library |
| `--machine <MACHINE>` | value | — | Optional active machine ID or `.machine.toml` path (tags preferred tools in the unified global catalog) |
| `--preferred-only` | flag | — | Show only tools preferred for the active machine |
| `--config-dir <CONFIG_DIR>` | value | — | Override user configuration root directory (`<dir>/default.tools.toml`) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-tools-inspect"></a>
##### `chipcutter tools inspect`

Inspect full cutter geometry, stickout, and cutting presets for a tool

```bash
chipcutter tools inspect [OPTIONS] <TARGET>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<TARGET>` | required | — | Tool ID/number/name (`T1`, `1`, or ID), OR a `.chip.toml`/`.chipz` project path when `--tool <id>` is supplied |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--tool <TOOL_FILTER>` | value | — | Tool ID, tool number (`1` or `T1`), or tool name when the positional argument is a project path |
| `--at-z <AT_Z>` | repeatable | — | Optional axial height `dZ` (mm above cutter tip, `>= 0`) at which to evaluate `R(dZ)`, `Dia(dZ)`, and profile zone (repeatable) |
| `--project <PROJECT>` | value | — | Optional `.chip.toml` or `.chipz` project providing the tool library |
| `--machine <MACHINE>` | value | — | Optional machine ID or `.machine.toml` path providing the tool library |
| `--config-dir <CONFIG_DIR>` | value | — | Override user configuration root directory (`<dir>/default.tools.toml`) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-tools-add"></a>
##### `chipcutter tools add`

Add a new cutting tool (any of the 11 cutter geometries) to a project or global tool library

```bash
chipcutter tools add [OPTIONS]
```

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--project <PROJECT>` | value | — | Target `.chip.toml` project file (edits global user library when omitted) |
| `--config-dir <CONFIG_DIR>` | value | — | Override user configuration root directory when editing the global tool library |
| `--id <ID>` | value | — | Optional explicit tool ID (auto-generated if omitted) |
| `--number <NUMBER>` | value | — | Optional tool number `T<n>` (defaults to next unused number) |
| `--name <NAME>` | value | — | Tool display name |
| `--vendor <VENDOR>` | value | — | Optional vendor label |
| `--product-id <PRODUCT_ID>` | value | — | Optional vendor SKU / product ID |
| `--units <UNITS>` | value | Default: `mm` | Native authoring units (`mm` or `in`) |
| `--spindle <SPINDLE>` | value | Default: `cw` | Spindle direction (`cw` or `ccw`) |
| `--coolant <COOLANT>` | value | Default: `flood` | Default coolant mode (`disabled`, `flood`, `mist`, `air-blast`) |
| `--type <TOOL_TYPE>` | value | Default: `flat` | Cutter geometry kind (`flat`, `bull-nose`, `ball`, `tapered-ball`, `chamfer`, `drill`, `face-mill`, `thread-mill`, `lollipop`, `slot-mill`, `dovetail`) |
| `--diameter <DIAMETER>` | value | Default: `6` | Cutting diameter (`mm`) |
| `--flutes <FLUTES>` | value | Default: `3` | Number of cutting flutes (`>= 1`) |
| `--flute-length <FLUTE_LENGTH>` | value | — | Flute / cutting length (`mm`; defaults to `3 * diameter` or type-appropriate value) |
| `--overall-length <OVERALL_LENGTH>` | value | — | Overall tool length (`mm`; defaults to `max(flute_length * 2.5, 50.0)`) |
| `--shank-diameter <SHANK_DIAMETER>` | value | — | Shank diameter (`mm`; defaults to `diameter`) |
| `--stickout <STICKOUT>` | value | — | Tool stickout / projection below holder (`mm`; defaults to `flute_length + 4.0`) |
| `--corner-radius <CORNER_RADIUS>` | value | — | Corner fillet radius (`mm`, for `bull-nose`, `face-mill`, `slot-mill`, `dovetail`) |
| `--tip-diameter <TIP_DIAMETER>` | value | — | Tip diameter (`mm`, flat tip for `chamfer` or ball tip for `tapered-ball`) |
| `--included-angle <INCLUDED_ANGLE>` | value | — | Included angle (`deg`, for `chamfer`) |
| `--taper-angle <TAPER_ANGLE>` | value | — | Per-side taper half-angle (`deg`, for `tapered-ball`; must satisfy `0 < angle < 45`) |
| `--point-angle <POINT_ANGLE>` | value | — | Drill point angle (`deg`, for `drill`) |
| `--outside-diameter <OUTSIDE_DIAMETER>` | value | — | Face mill body outside diameter (`mm`, for `face-mill`) |
| `--neck-diameter <NECK_DIAMETER>` | value | — | Relieved neck diameter (`mm`, for `thread-mill`, `lollipop`, `slot-mill`, `dovetail`) |
| `--neck-length <NECK_LENGTH>` | value | — | Relieved neck reach length (`mm`, for `thread-mill`, `lollipop`, `slot-mill`, `dovetail`) |
| `--pitch <PITCH>` | value | — | Thread pitch (`mm`, for `thread-mill`) |
| `--teeth-count <TEETH_COUNT>` | value | — | Thread tooth count (for `thread-mill`) |
| `--thread-angle <THREAD_ANGLE>` | value | — | Thread profile included angle (`deg`, for `thread-mill`) |
| `--cutting-thickness <CUTTING_THICKNESS>` | value | — | Slot cutter disc thickness (`mm`, for `slot-mill`) |
| `--side-angle <SIDE_ANGLE>` | value | — | Dovetail side angle (`deg`, for `dovetail`) |
| `--cutting-height <CUTTING_HEIGHT>` | value | — | Dovetail cutting height (`mm`, for `dovetail`) |
| `--tool-json <TOOL_JSON>` | value | — | Optional partial/full `Tool` JSON patch (inline or `@file.json`) |
| `-o`, `--output <OUTPUT>` | value | — | Optional output path (when `--project` is set, overwrites in place if omitted) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-tools-edit"></a>
##### `chipcutter tools edit`

Edit an existing cutting tool's dimensions, stickout, spindle/coolant, or metadata

```bash
chipcutter tools edit [OPTIONS] <TOOL>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<TOOL>` | required | — | Tool ID, tool number (`1` or `T1`), or tool name to edit |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--project <PROJECT>` | value | — | Target `.chip.toml` project file (edits global user library when omitted) |
| `--config-dir <CONFIG_DIR>` | value | — | Override user configuration root directory when editing the global tool library |
| `--name <NAME>` | value | — | Update tool display name |
| `--number <NUMBER>` | value | — | Update tool number `T<n>` (also updates length/diameter offset numbers) |
| `--vendor <VENDOR>` | value | — | Update vendor label |
| `--product-id <PRODUCT_ID>` | value | — | Update product ID |
| `--spindle <SPINDLE>` | value | — | Update spindle direction (`cw` or `ccw`) |
| `--coolant <COOLANT>` | value | — | Update default coolant mode (`disabled`, `flood`, `mist`, `air-blast`) |
| `--diameter <DIAMETER>` | value | — | Update cutting diameter (`mm`) |
| `--flutes <FLUTES>` | value | — | Update flute count |
| `--flute-length <FLUTE_LENGTH>` | value | — | Update flute / cutting length (`mm`) |
| `--overall-length <OVERALL_LENGTH>` | value | — | Update overall length (`mm`) |
| `--shank-diameter <SHANK_DIAMETER>` | value | — | Update shank diameter (`mm`) |
| `--stickout <STICKOUT>` | value | — | Update holder stickout / projection length (`mm`) |
| `--corner-radius <CORNER_RADIUS>` | value | — | Update corner radius (`mm`) |
| `--tip-diameter <TIP_DIAMETER>` | value | — | Update tip diameter (`mm`, flat tip for `chamfer` or ball tip for `tapered-ball`) |
| `--included-angle <INCLUDED_ANGLE>` | value | — | Update included angle (`deg`, for `chamfer`) |
| `--taper-angle <TAPER_ANGLE>` | value | — | Update per-side taper half-angle (`deg`, for `tapered-ball`) |
| `--tool-json <TOOL_JSON>` | value | — | Optional partial/full `Tool` JSON patch (inline or `@file.json`) |
| `-o`, `--output <OUTPUT>` | value | — | Optional output path (when `--project` is set, overwrites in place if omitted) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-tools-duplicate"></a>
##### `chipcutter tools duplicate`

Duplicate an existing cutting tool with a new ID and tool number

```bash
chipcutter tools duplicate [OPTIONS] <TOOL>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<TOOL>` | required | — | Source tool ID, tool number (`1` or `T1`), or tool name |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--new-id <NEW_ID>` | value | — | Optional new tool ID (auto-generated if omitted) |
| `--name <NAME>` | value | — | Optional new tool display name |
| `--number <NUMBER>` | value | — | Optional new tool number (defaults to next unused number) |
| `--project <PROJECT>` | value | — | Target `.chip.toml` project file (edits global user library when omitted) |
| `--config-dir <CONFIG_DIR>` | value | — | Override user configuration root directory when editing the global tool library |
| `-o`, `--output <OUTPUT>` | value | — | Optional output path |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-tools-remove"></a>
##### `chipcutter tools remove`

Remove a cutting tool from a project (refuses in-use tools unless `--force`) or global library

```bash
chipcutter tools remove [OPTIONS] <TOOL>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<TOOL>` | required | — | Target tool ID, tool number (`1` or `T1`), or tool name |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--force` | flag | — | In project mode, force removal even if referenced by operations (detaches tool from those ops) |
| `--project <PROJECT>` | value | — | Target `.chip.toml` project file (edits global user library when omitted) |
| `--config-dir <CONFIG_DIR>` | value | — | Override user configuration root directory when editing the global tool library |
| `-o`, `--output <OUTPUT>` | value | — | Optional output path |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-tools-prune-unused"></a>
##### `chipcutter tools prune-unused`

Prune all embedded project tools not referenced by any operation

```bash
chipcutter tools prune-unused [OPTIONS]
```

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--project <PROJECT>` | required, value | — | Target `.chip.toml` project file |
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-tools-sync-from-machine"></a>
##### `chipcutter tools sync-from-machine`

Sync tools from a machine definition (defaults to project's active machine) into a project

```bash
chipcutter tools sync-from-machine [OPTIONS]
```

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--project <PROJECT>` | required, value | — | Target `.chip.toml` project file |
| `--machine <MACHINE>` | value | — | Optional machine ID or `.machine.toml` path (defaults to project's active machine) |
| `--config-dir <CONFIG_DIR>` | value | — | Override user configuration root directory for custom machine lookup |
| `--prune-unused` | flag | — | Also prune unreferenced embedded tools after syncing |
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (overwrites `project` in place if omitted) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-tools-preset"></a>
##### `chipcutter tools preset`

Manage per-material cutting presets on a tool (`add`, `delete`)

```bash
chipcutter tools preset <COMMAND>
```

| Subcommand | Summary |
|---|---|
| [`add`](#cmd-tools-preset-add) | Add (or replace) a per-material cutting preset on a tool |
| [`delete`](#cmd-tools-preset-delete) | Delete a cutting preset by ID from a tool |

<a id="cmd-tools-preset-add"></a>
##### `chipcutter tools preset add`

Add (or replace) a per-material cutting preset on a tool

```bash
chipcutter tools preset add [OPTIONS]
```

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--project <PROJECT>` | value | — | Target `.chip.toml` project file (edits global user library when omitted) |
| `--config-dir <CONFIG_DIR>` | value | — | Override user configuration root directory when editing the global tool library |
| `--tool <TOOL>` | required, value | — | Target tool ID, tool number (`1` or `T1`), or tool name |
| `--id <ID>` | value | — | Optional explicit preset ID (auto-derived from name/material if omitted) |
| `--name <NAME>` | value | — | Preset display name (e.g. `Alu 6061 Roughing`; optional when `--material-id` or `--derive` is set) |
| `--material <MATERIAL>` | value | — | Target material label (optional when `--material-id` is set, which populates the canonical material name) |
| `--material-id <MATERIAL_ID>` | value | — | Canonical built-in workpiece material ID (validated against built-in catalog; populates both `material_id` and `material`) |
| `--derive` | flag | — | Auto-populate physics-derived defaults (RPM/SFM/chipload/feed/ap/ae/coolant) from `--material-id`; explicit flags override |
| `--machine <MACHINE>` | value | — | Optional machine ID or `.machine.toml` path providing the spindle RPM ceiling when `--derive` is set |
| `--sfm <SFM>` | value | — | Surface cutting speed `Vc` in `m/min` (mutually exclusive with `--rpm`) |
| `--rpm <RPM>` | value | — | Spindle speed in `RPM` (mutually exclusive with `--sfm`) |
| `--chipload <CHIPLOAD>` | value | — | Target chipload `fz` in `mm/tooth` (mutually exclusive with `--feed`) |
| `--feed <FEED>` | value | — | Linear cutting feedrate `Vf` in `mm/min` (mutually exclusive with `--chipload`) |
| `--stepdown <STEPDOWN>` | value | — | Default axial stepdown (`mm`; defaults to derived value with `--derive`, otherwise `2.0`) |
| `--stepover <STEPOVER>` | value | — | Default radial stepover (`mm`; defaults to derived value with `--derive`, otherwise `2.4`) |
| `--optimal-load <OPTIMAL_LOAD>` | value | — | Optional Adaptive Clearing optimal radial load (`mm`) |
| `--coolant <COOLANT>` | value | — | Optional coolant override (`disabled`, `flood`, `mist`, `air-blast`) |
| `-o`, `--output <OUTPUT>` | value | — | Optional output path |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-tools-preset-delete"></a>
##### `chipcutter tools preset delete`

Delete a cutting preset by ID from a tool

```bash
chipcutter tools preset delete [OPTIONS]
```

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--project <PROJECT>` | value | — | Target `.chip.toml` project file (edits global user library when omitted) |
| `--config-dir <CONFIG_DIR>` | value | — | Override user configuration root directory when editing the global tool library |
| `--tool <TOOL>` | required, value | — | Target tool ID, tool number (`1` or `T1`), or tool name |
| `--preset <PRESET>` | required, value | — | Preset ID (or name) to delete |
| `-o`, `--output <OUTPUT>` | value | — | Optional output path |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-tools-add-preset"></a>
##### `chipcutter tools add-preset`

Add (or replace) a per-material cutting preset on a tool (shorthand for `tools preset add`)

```bash
chipcutter tools add-preset [OPTIONS]
```

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--project <PROJECT>` | value | — | Target `.chip.toml` project file (edits global user library when omitted) |
| `--config-dir <CONFIG_DIR>` | value | — | Override user configuration root directory when editing the global tool library |
| `--tool <TOOL>` | required, value | — | Target tool ID, tool number (`1` or `T1`), or tool name |
| `--id <ID>` | value | — | Optional explicit preset ID (auto-derived from name/material if omitted) |
| `--name <NAME>` | value | — | Preset display name (e.g. `Alu 6061 Roughing`; optional when `--material-id` or `--derive` is set) |
| `--material <MATERIAL>` | value | — | Target material label (optional when `--material-id` is set, which populates the canonical material name) |
| `--material-id <MATERIAL_ID>` | value | — | Canonical built-in workpiece material ID (validated against built-in catalog; populates both `material_id` and `material`) |
| `--derive` | flag | — | Auto-populate physics-derived defaults (RPM/SFM/chipload/feed/ap/ae/coolant) from `--material-id`; explicit flags override |
| `--machine <MACHINE>` | value | — | Optional machine ID or `.machine.toml` path providing the spindle RPM ceiling when `--derive` is set |
| `--sfm <SFM>` | value | — | Surface cutting speed `Vc` in `m/min` (mutually exclusive with `--rpm`) |
| `--rpm <RPM>` | value | — | Spindle speed in `RPM` (mutually exclusive with `--sfm`) |
| `--chipload <CHIPLOAD>` | value | — | Target chipload `fz` in `mm/tooth` (mutually exclusive with `--feed`) |
| `--feed <FEED>` | value | — | Linear cutting feedrate `Vf` in `mm/min` (mutually exclusive with `--chipload`) |
| `--stepdown <STEPDOWN>` | value | — | Default axial stepdown (`mm`; defaults to derived value with `--derive`, otherwise `2.0`) |
| `--stepover <STEPOVER>` | value | — | Default radial stepover (`mm`; defaults to derived value with `--derive`, otherwise `2.4`) |
| `--optimal-load <OPTIMAL_LOAD>` | value | — | Optional Adaptive Clearing optimal radial load (`mm`) |
| `--coolant <COOLANT>` | value | — | Optional coolant override (`disabled`, `flood`, `mist`, `air-blast`) |
| `-o`, `--output <OUTPUT>` | value | — | Optional output path |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-tools-import-fusion"></a>
##### `chipcutter tools import-fusion`

Convert a Fusion 360 `.json` or `.tools` (ZIP) library into a native `.tools.toml` file

```bash
chipcutter tools import-fusion [OPTIONS] <INPUT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<INPUT>` | required | — | Input Fusion 360 `.json` or `.tools` file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `-o`, `--output <OUTPUT>` | required, value | — | Output `.tools.toml` destination path |
| `--name <NAME>` | value | — | Optional custom library name |

<a id="cmd-tools-calc"></a>
##### `chipcutter tools calc`

Coupled SFM/RPM/chipload/feed and radial chip-thinning calculator

```bash
chipcutter tools calc [OPTIONS]
```

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--diameter <DIAMETER>` | required, value | — | Cutter diameter in millimeters (`D`) |
| `--flutes <FLUTES>` | required, value | — | Number of cutting flutes (`z`) |
| `--sfm <SFM>` | value | — | Surface cutting speed `Vc` in `m/min` (mutually exclusive with `--rpm`) |
| `--rpm <RPM>` | value | — | Spindle speed in `RPM` (mutually exclusive with `--sfm`) |
| `--chipload <CHIPLOAD>` | value | — | Target chipload `fz` in `mm/tooth` (mutually exclusive with `--feed`) |
| `--feed <FEED>` | value | — | Linear cutting feedrate `Vf` in `mm/min` (mutually exclusive with `--chipload`) |
| `--ae <AE>` | value | — | Radial engagement / stepover `ae` in millimeters for radial chip-thinning compensation |
| `--max-thinning-mult <MAX_THINNING_MULT>` | value | Default: `2.5` | Maximum radial chip-thinning feed boost multiplier (clamped to `[1.0, 5.0]`) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-tools-match-preset"></a>
##### `chipcutter tools match-preset`

Match the best cutting preset on a tool for a workpiece material (with family fallback)

```bash
chipcutter tools match-preset [OPTIONS]
```

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--project <PROJECT>` | value | — | Optional `.chip.toml` or `.chipz` project providing the tool library |
| `--machine <MACHINE>` | value | — | Optional machine ID or `.machine.toml` path providing the active machine context |
| `--config-dir <CONFIG_DIR>` | value | — | Override user configuration root directory for global tool/machine lookup |
| `--tool <TOOL>` | required, value | — | Tool ID, tool number (`1` or `T1`), or tool name to inspect |
| `--material <MATERIAL>` | required, value | — | Target workpiece material ID (e.g. `aluminum-6063-t5`, `brass-c360`, `mild-steel-1018`) |
| `--derive-if-mismatch` | flag | — | Synthesize a physics-derived preset when no authored preset matches (`quality == mismatch`) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-tools-materials"></a>
##### `chipcutter tools materials`

List the curated built-in workpiece material physics catalog

```bash
chipcutter tools materials [OPTIONS]
```

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-machines"></a>
#### `chipcutter machines`

Machine definition utilities (`list`, `inspect`, `clone`, `edit`, `delete`, `export`, `import`)

```bash
chipcutter machines <COMMAND>
```

| Subcommand | Summary |
|---|---|
| [`list`](#cmd-machines-list) | List all built-in (read-only) and custom user machine definitions |
| [`inspect`](#cmd-machines-inspect) | Print full specifications and tool library for a machine ID or `.machine.toml` path |
| [`clone`](#cmd-machines-clone) | Clone any built-in or custom machine (plus its tool set) into user configuration space |
| [`edit`](#cmd-machines-edit) | Edit a custom user machine definition (built-in machines are strictly read-only) |
| [`delete`](#cmd-machines-delete) | Delete a custom user machine definition (built-in machines are strictly read-only) |
| [`export`](#cmd-machines-export) | Export any machine definition and its full tool set as a shareable `.machine.toml` |
| [`import`](#cmd-machines-import) | Validate and import a shared `.machine.toml` into user configuration space |

<a id="cmd-machines-list"></a>
##### `chipcutter machines list`

List all built-in (read-only) and custom user machine definitions

```bash
chipcutter machines list [OPTIONS]
```

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--config-dir <CONFIG_DIR>` | value | — | Override user configuration root directory (searches `<dir>/machines`) |
| `--project-dir <PROJECT_DIR>` | value | — | Optional project directory for project-local custom machine precedence |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-machines-inspect"></a>
##### `chipcutter machines inspect`

Print full specifications and tool library for a machine ID or `.machine.toml` path

```bash
chipcutter machines inspect [OPTIONS] [ID]
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<ID>` | optional | — | Machine preset ID (e.g. `generic`, `milo-1.5`, `carvera`, `carvera-air`, `carvera-z1`; mutually exclusive with `--file`) |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--file <FILE>` | value | — | Explicit external `.machine.toml` file path to inspect (mutually exclusive with positional `<ID>`) |
| `--config-dir <CONFIG_DIR>` | value | — | Override user configuration root directory (searches `<dir>/machines`) |
| `--project-dir <PROJECT_DIR>` | value | — | Optional project directory for project-local custom machine precedence |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-machines-clone"></a>
##### `chipcutter machines clone`

Clone any built-in or custom machine (plus its tool set) into user configuration space

```bash
chipcutter machines clone [OPTIONS] <SOURCE> <NEW_ID>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<SOURCE>` | required | — | Source machine ID or `.machine.toml` path to clone |
| `<NEW_ID>` | required | — | New custom machine slug ID (e.g. `my-milo`) |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--name <NAME>` | value | — | Optional display name for the cloned machine |
| `--config-dir <CONFIG_DIR>` | value | — | Override user configuration root directory (stores machines under `<dir>/machines`) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-machines-edit"></a>
##### `chipcutter machines edit`

Edit a custom user machine definition (built-in machines are strictly read-only)

```bash
chipcutter machines edit [OPTIONS] [ID]
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<ID>` | optional | — | Custom machine preset ID to edit (built-in IDs are rejected with BuiltInReadOnly; mutually exclusive with `--file`) |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--file <FILE>` | value | — | Explicit external `.machine.toml` file path to edit in place (mutually exclusive with positional `<ID>`) |
| `--from-file <FROM_FILE>` | value | — | Replace machine fields from an existing `.machine.toml` file before applying field overrides |
| `--save-file <SAVE_FILE>` | value | — | Save the edited machine definition to an explicit `.machine.toml` file path instead of user config space |
| `--name <NAME>` | value | — | Update display name |
| `--manufacturer <MANUFACTURER>` | value | — | Update manufacturer label |
| `--description <DESCRIPTION>` | value | — | Update description |
| `--travel-x <TRAVEL_X>` | value | — | Update X-axis travel (`mm`) |
| `--travel-y <TRAVEL_Y>` | value | — | Update Y-axis travel (`mm`) |
| `--travel-z <TRAVEL_Z>` | value | — | Update Z-axis travel (`mm`) |
| `--min-rpm <MIN_RPM>` | value | — | Update minimum spindle speed (`RPM`) |
| `--max-rpm <MAX_RPM>` | value | — | Update maximum spindle speed (`RPM`) |
| `--power-watts <POWER_WATTS>` | value | — | Update spindle motor rated power (`W`) |
| `--default-post <DEFAULT_POST>` | value | — | Update default 3-axis post-processor preset ID (mutually exclusive with `--default-post-file`) |
| `--default-post-file <DEFAULT_POST_FILE>` | value | — | Update default 3-axis post-processor to an external `.post.toml` path (mutually exclusive with `--default-post`) |
| `--default-post-4axis <DEFAULT_POST_4AXIS>` | value | — | Update default 4-axis post-processor preset ID (mutually exclusive with `--default-post-4axis-file`) |
| `--default-post-4axis-file <DEFAULT_POST_4AXIS_FILE>` | value | — | Update default 4-axis post-processor to an external `.post.toml` path (mutually exclusive with `--default-post-4axis`) |
| `--preamble <PREAMBLE>` | repeatable | — | Set custom program preamble G-code lines (repeatable; mutually exclusive with `--clear-preamble`) |
| `--clear-preamble` | flag | — | Clear custom preamble override so the machine inherits its linked post-processor's header |
| `--postamble <POSTAMBLE>` | repeatable | — | Set custom program postamble G-code lines (repeatable; mutually exclusive with `--clear-postamble`) |
| `--clear-postamble` | flag | — | Clear custom postamble override so the machine inherits its linked post-processor's footer |
| `--on-preamble-divergence <ON_PREAMBLE_DIVERGENCE>` | value | Default: `error` | Policy when switching default post-processor with customized preamble/postamble (`keep`, `overwrite`, or `error`) |
| `--max-rapid-xy <MAX_RAPID_XY>` | value | — | Update maximum XY rapid rate (`mm/min`) |
| `--max-rapid-z <MAX_RAPID_Z>` | value | — | Update maximum Z rapid rate (`mm/min`) |
| `--max-cut-xy <MAX_CUT_XY>` | value | — | Update maximum XY cutting feedrate (`mm/min`) |
| `--max-cut-z <MAX_CUT_Z>` | value | — | Update maximum Z cutting feedrate (`mm/min`) |
| `--accel <ACCEL>` | value | — | Update axis acceleration (`mm/s^2`) |
| `--config-dir <CONFIG_DIR>` | value | — | Override user configuration root directory (stores machines under `<dir>/machines`) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-machines-delete"></a>
##### `chipcutter machines delete`

Delete a custom user machine definition (built-in machines are strictly read-only)

```bash
chipcutter machines delete [OPTIONS] <ID>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<ID>` | required | — | Custom machine ID to delete (built-in IDs are rejected with BuiltInReadOnly) |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--config-dir <CONFIG_DIR>` | value | — | Override user configuration root directory (deletes from `<dir>/machines`) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-machines-export"></a>
##### `chipcutter machines export`

Export any machine definition and its full tool set as a shareable `.machine.toml`

```bash
chipcutter machines export [OPTIONS] <ID>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<ID>` | required | — | Machine ID or `.machine.toml` path to export |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `-o`, `--output <OUTPUT>` | required, value | — | Output `.machine.toml` destination path |
| `--config-dir <CONFIG_DIR>` | value | — | Override user configuration root directory (searches `<dir>/machines`) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-machines-import"></a>
##### `chipcutter machines import`

Validate and import a shared `.machine.toml` into user configuration space

```bash
chipcutter machines import [OPTIONS] <INPUT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<INPUT>` | required | — | Input `.machine.toml` file path |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--id <ID>` | value | — | Optional explicit custom machine ID override (auto-disambiguated if omitted) |
| `--config-dir <CONFIG_DIR>` | value | — | Override user configuration root directory (imports into `<dir>/machines`) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-posts"></a>
#### `chipcutter posts`

Post-processor profile utilities (`list`, `inspect`, `clone`, `edit`, `delete`, `export`, `import`)

```bash
chipcutter posts <COMMAND>
```

| Subcommand | Summary |
|---|---|
| [`list`](#cmd-posts-list) | List all built-in (read-only) and custom user post-processor profiles |
| [`inspect`](#cmd-posts-inspect) | Inspect full dialect settings for a post profile ID or `.post.toml` file path |
| [`clone`](#cmd-posts-clone) | Clone any built-in or custom post profile into mutable user configuration space |
| [`edit`](#cmd-posts-edit) | Edit a custom user post-processor profile (built-in profiles are strictly read-only) |
| [`delete`](#cmd-posts-delete) | Delete a custom user post-processor profile (built-in profiles are strictly read-only) |
| [`export`](#cmd-posts-export) | Export any built-in or custom post profile to a shareable `.post.toml` file |
| [`import`](#cmd-posts-import) | Validate and import a `.post.toml` file into user configuration space |

<a id="cmd-posts-list"></a>
##### `chipcutter posts list`

List all built-in (read-only) and custom user post-processor profiles

```bash
chipcutter posts list [OPTIONS]
```

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--config-dir <CONFIG_DIR>` | value | — | Override user configuration root directory (stores posts under `<dir>/posts`) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-posts-inspect"></a>
##### `chipcutter posts inspect`

Inspect full dialect settings for a post profile ID or `.post.toml` file path

```bash
chipcutter posts inspect [OPTIONS] [ID]
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<ID>` | optional | — | Post-processor preset ID (e.g. `grbl`, `grblhal_atc`, `linuxcnc`; mutually exclusive with `--file`) |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--file <FILE>` | value | — | Explicit external `.post.toml` file path to inspect (mutually exclusive with positional `<ID>`) |
| `--config-dir <CONFIG_DIR>` | value | — | Override user configuration root directory (searches `<dir>/posts`) |
| `--project-dir <PROJECT_DIR>` | value | — | Optional project directory for project-local custom post-processor precedence |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-posts-clone"></a>
##### `chipcutter posts clone`

Clone any built-in or custom post profile into mutable user configuration space

```bash
chipcutter posts clone [OPTIONS] <SOURCE> <NEW_ID>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<SOURCE>` | required | — | Source post profile ID or `.post.toml` path to clone |
| `<NEW_ID>` | required | — | New custom post profile slug ID (e.g. `my_grbl`) |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--name <NAME>` | value | — | Optional human-readable display name for the cloned profile |
| `--config-dir <CONFIG_DIR>` | value | — | Override user configuration root directory (stores posts under `<dir>/posts`) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-posts-edit"></a>
##### `chipcutter posts edit`

Edit a custom user post-processor profile (built-in profiles are strictly read-only)

```bash
chipcutter posts edit [OPTIONS] [ID]
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<ID>` | optional | — | Custom post-processor preset ID to edit (built-in IDs are rejected with BuiltInReadOnly; mutually exclusive with `--file`) |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--file <FILE>` | value | — | Explicit external `.post.toml` file path to edit in place (mutually exclusive with positional `<ID>`) |
| `--from-file <FROM_FILE>` | value | — | Replace profile fields from an existing `.post.toml` file before applying field overrides |
| `--save-file <SAVE_FILE>` | value | — | Save the edited post-processor profile to an explicit `.post.toml` file path instead of user config space |
| `--name <NAME>` | value | — | Update display name |
| `--description <DESCRIPTION>` | value | — | Update description |
| `--extension <EXTENSION>` | value | — | Update output file extension (e.g. `nc`, `ngc`, `gcode`) |
| `--units <UNITS>` | value | — | Update output units (`mm` or `in`) |
| `--coord-decimals <COORD_DECIMALS>` | value | — | Update coordinate decimal places |
| `--feed-decimals <FEED_DECIMALS>` | value | — | Update feedrate decimal places |
| `--comment-style <COMMENT_STYLE>` | value | — | Update comment syntax (`parentheses` or `semicolon`) |
| `--arc-mode <ARC_MODE>` | value | — | Update arc center mode (`incremental_ijk`, `absolute_ijk`, or `radius`) |
| `--tool-change-mode <TOOL_CHANGE_MODE>` | value | — | Update tool change mode (`m6`, `split_files_by_tool`, or `ignore_if_single_tool`) |
| `--expand-drill-cycles <EXPAND_DRILL_CYCLES>` | value | Values: `true`, `false` | Update whether canned drill cycles are expanded to G0/G1 moves (`true` or `false`) |
| `--rapid-rate <RAPID_RATE>` | value | — | Update assumed rapid traverse rate (`mm/min`) |
| `--accel <ACCEL>` | value | — | Update assumed axis acceleration (`mm/s^2`) |
| `--tool-change-time <TOOL_CHANGE_TIME>` | value | — | Update assumed tool change duration (`sec`) |
| `--max-line-length <MAX_LINE_LENGTH>` | value | — | Update maximum G-code line length (`0` clears limit) |
| `--config-dir <CONFIG_DIR>` | value | — | Override user configuration root directory (stores posts under `<dir>/posts`) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-posts-delete"></a>
##### `chipcutter posts delete`

Delete a custom user post-processor profile (built-in profiles are strictly read-only)

```bash
chipcutter posts delete [OPTIONS] <ID>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<ID>` | required | — | Custom post-processor profile ID to delete (built-in IDs are rejected with BuiltInReadOnly) |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--config-dir <CONFIG_DIR>` | value | — | Override user configuration root directory (deletes from `<dir>/posts`) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-posts-export"></a>
##### `chipcutter posts export`

Export any built-in or custom post profile to a shareable `.post.toml` file

```bash
chipcutter posts export [OPTIONS] <ID>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<ID>` | required | — | Post-processor profile ID or `.post.toml` path to export |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `-o`, `--output <OUTPUT>` | required, value | — | Destination `.post.toml` output path |
| `--config-dir <CONFIG_DIR>` | value | — | Override user configuration root directory (searches `<dir>/posts`) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-posts-import"></a>
##### `chipcutter posts import`

Validate and import a `.post.toml` file into user configuration space

```bash
chipcutter posts import [OPTIONS] <INPUT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<INPUT>` | required | — | Input `.post.toml` file path to validate and import |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--config-dir <CONFIG_DIR>` | value | — | Override user configuration root directory (imports into `<dir>/posts`) |
| `--json` | flag | — | Emit structured JSON output to stdout |

<a id="cmd-list-posts"></a>
#### `chipcutter list-posts`

List all built-in and discovered custom post-processor profiles (backward-compatible alias for `posts list`)

```bash
chipcutter list-posts
```

---

### Category: Automation

Associative STEP revision re-matching, portable .chipz archive packaging, deterministic test fixture generation, and headless MCP/CI automation.

<a id="cmd-generate-sample-step"></a>
#### `chipcutter generate-sample-step`

Write ChipCutter's programmatic machined sample STEP file (and optional `.chip.toml` job) to disk

```bash
chipcutter generate-sample-step [OPTIONS] <OUTPUT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<OUTPUT>` | required | — | Output `.step` file path |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--multi-feature` | flag | — | Generate the Milestone 2 multi-feature bracket (with blind pocket/hole + 4 mounting holes) |
| `--tilted` | flag | — | Tilt the generated multi-feature bracket by 30° X / 25° Z to test WCS alignment |
| `--cam-torture` | flag | — | Generate the Milestone 3 CAM torture block (island pocket, open step, wide bore, 45° bevel) |
| `--undercut-block` | flag | — | Generate the Undercut & 3D Deburr block (M8 T-Slot, 60° Dovetail, Lollipop overhang groove, & 3D deburr rims) |
| `--revision-v1` | flag | — | Generate v1 of the Milestone 5 associative reload revision pair |
| `--revision-v2` | flag | — | Generate v2 of the Milestone 5 associative reload revision pair (resized pocket, moved/deleted holes) |
| `--tutorial <TUTORIAL>` | value | — | Generate a tutorial starter (`01-facing`, `02-contour`, `03-pocket`, `04-drill-bore`, `05-adaptive-rest`, `06-chamfer-trace`, `07-vcarve-medial`, `07-vcarve-inlay`, `13-pure2d-dxf`, `14-reload-v1`, `14-reload-v2`, `16-orient-stl`, `16-orient-step`, `18-thread-milling`, etc.) |
| `--project-out <PROJECT_OUT>` | value | — | Optional path to also write a seeded `.chip.toml` CAM project referencing `output` |
| `--empty-project` | flag | — | When combined with `--tutorial` and `--project-out`, write an empty 0-operation starter project (Stock & WCS only) |
| `--machine <MACHINE>` | value | — | Optional target CNC machine definition ID (e.g. `generic`, `milo-1.5`, `milo-2.0`, `voron-cascade`, `carvera`, `carvera-air`, `carvera-z1`) to record on the generated project |

<a id="cmd-reload-step"></a>
#### `chipcutter reload-step`

Reload an updated STEP model into a `.chip.toml` project and re-bind selections via `GeometricSignature`

```bash
chipcutter reload-step [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Path to `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--model <MODEL>` | value | — | Optional target model ID to reload (defaults to the project's primary part model when omitted) |
| `--step <STEP>` | value | — | Path to revised `.step` / `.stp` model (defaults to re-reading the target model's existing path if omitted) |
| `-o`, `--output <OUTPUT>` | value | — | Optional output `.chip.toml` path (updates `project` in-place if omitted) |
| `--allow-needs-repick` | flag | — | Exit 0 even if one or more deleted/ambiguous features require manual re-pick |
| `--json` | flag | — | Emit structured JSON reload & re-binding report to stdout |

<a id="cmd-bundle"></a>
#### `chipcutter bundle`

Portable `.chipz` archive utilities (`pack` / `unpack`, `09-persistence-cli.md` §2)

```bash
chipcutter bundle <COMMAND>
```

| Subcommand | Summary |
|---|---|
| [`pack`](#cmd-bundle-pack) | Pack a `.chip.toml` project, its STEP models, and custom `.post.toml` files into a portable `.chipz` archive |
| [`unpack`](#cmd-bundle-unpack) | Unpack a `.chipz` bundle archive into a directory on disk |

<a id="cmd-bundle-pack"></a>
##### `chipcutter bundle pack`

Pack a `.chip.toml` project, its STEP models, and custom `.post.toml` files into a portable `.chipz` archive

```bash
chipcutter bundle pack [OPTIONS] <PROJECT>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<PROJECT>` | required | — | Input `.chip.toml` project file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `-o`, `--output <OUTPUT>` | required, value | — | Destination `.chipz` bundle file |
| `--allow-external-assets` | flag | — | Explicitly allow packing asset files located outside the project directory or with non-standard extensions |

<a id="cmd-bundle-unpack"></a>
##### `chipcutter bundle unpack`

Unpack a `.chipz` bundle archive into a directory on disk

```bash
chipcutter bundle unpack [OPTIONS] <ARCHIVE>
```

**Positional Arguments**

| Argument | Required | Default / Values | Description |
|---|---|---|---|
| `<ARCHIVE>` | required | — | Input `.chipz` bundle file |

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `-o`, `--output-dir <OUTPUT_DIR>` | required, value | — | Destination directory to extract `project.chip.toml`, `models/`, and `posts/` |

<a id="cmd-mcp"></a>
#### `chipcutter mcp`

Start ChipCutter's standalone headless Model Context Protocol (MCP) server over `stdio` or Streamable HTTP

```bash
chipcutter mcp [OPTIONS]
```

**Options & Flags**

| Flag | Type | Default / Values | Description |
|---|---|---|---|
| `--transport <TRANSPORT>` | value | Default: `stdio`<br>Values: `stdio`, `http` | MCP transport mode (`stdio` or `http`) |
| `--host <HOST>` | value | Default: `127.0.0.1` | Bind IP address for `--transport http` (non-loopback addresses require `--token` or `CHIPCUTTER_MCP_TOKEN`) |
| `--port <PORT>` | value | Default: `7842` | TCP port for `--transport http` (`0` picks an OS-assigned ephemeral port) |
| `--project <PROJECT>` | value | — | Optional `.chip.toml` project file or `.chipz` bundle preloaded into the MCP session on startup |
| `--config-dir <CONFIG_DIR>` | value | — | Optional isolated user configuration root directory for custom tools, machines, and posts (also honors `CHIPCUTTER_CONFIG_DIR`) |
| `--token <TOKEN>` | value | — | Optional bearer token for loopback HTTP; mandatory for any non-loopback `--host` (also honors `CHIPCUTTER_MCP_TOKEN`) |

---

## JSON Output Contract (`--json`)

Commands accepting `--json` emit a single deterministic JSON document to `stdout` while routing human logs and `RUST_LOG` diagnostics strictly to `stderr`.

### Project, Setup, Sketch, Operation, Keep-Out, & Workholding (`--json`)

- **Applies to:** `project info | setup inspect | sketch inspect | op inspect | workholding list`
- **Contract:** Authoring commands emit deterministic JSON objects describing mutated or inspected project state, resolved WCS/stock transforms, preset match quality, and fixture bounding boxes.

```json
{
  "schema_version": 3,
  "project_name": "CLI Batch Bracket",
  "display_units": "mm",
  "effective_machine_id": "voron-cascade",
  "workpiece_material_id": "aluminum-6061-t6",
  "workpiece_material_name": "Aluminum 6061-T6",
  "preset_match_summary": { "exact": 4, "family": 0, "mismatch": 0, "auto_derived": 4 },
  "pure_2d": true,
  "models": [],
  "sketches": [{ "id": "sk_main", "name": "Main Layout", "entity_count": 5 }],
  "avoid_regions": [{ "id": "ko_clamps", "name": "Outer Clamp Zones" }],
  "tools": [{ "id": "t_flat_3mm", "number": 10, "name": "3mm 3FL AlTiN Flat" }],
  "setups": [{ "id": "setup_1", "name": "Setup 1", "operation_count": 4, "fixture_count": 3 }]
}
```

### CAD Inspection, Metrology, Reach, & Physics Advisor (`--json`)

- **Applies to:** `inspect | measure | reach | advisor check | advisor fix`
- **Contract:** Geometry inspection and pre-flight physics commands output exact f64 bounds, cylindrical bore/face entities, concave minimum-radius reach issues, and spindle/deflection machinability findings.

```json
{
  "project_name": "CAM Torture Block",
  "machine_id": "milo-1.5",
  "passed": true,
  "error_count": 0,
  "warning_count": 1,
  "diagnostics": [],
  "physics": {
    "critical_count": 0,
    "warning_count": 1,
    "operations": [
      { "op_id": "op_1", "spindle_load_pct": 24.5, "tip_deflection_um": 3.8, "mrr_cm3_min": 4.2 }
    ]
  }
}
```

### Toolpath Generation, Simulation, `build_summary.json`, & Reload (`--json`)

- **Applies to:** `generate | simulate --report | build (build_summary.json) | reload-step`
- **Contract:** Pipeline commands report per-operation move counts, cycle time estimates, 6-rule crash/gouge/fixture counts, Tri-Dexel/Heightmap stock error-volume & RMS metrology, and emitted G-code file manifests.

```json
{
  "project_name": "CAM Torture Block",
  "passed": true,
  "setups": [
    {
      "setup_id": "setup_1",
      "setup_name": "Setup 1",
      "engine": "tri_dexel",
      "resolution": "fine",
      "total_time_sec": 184.2,
      "total_time_hms": "00:03:04",
      "removed_volume_mm3": 14820.5,
      "critical_error_count": 0,
      "warning_count": 0,
      "diagnostics": []
    }
  ]
}
```

### Tools, Materials, Machines, & Post-Processor Libraries (`--json`)

- **Applies to:** `tools list | tools calc | tools match-preset | machines list | posts list`
- **Contract:** Library commands return normalized catalog entries (built-in read-only vs. user-owned), coupled SFM/chipload/chip-thinning calculations, and machine/post metadata.

```json
{
  "rpm": 10610,
  "surface_speed_m_min": 200.0,
  "chipload_mm_tooth": 0.04,
  "feedrate_mm_min": 1273.2,
  "radial_thinning": {
    "active": true,
    "adjusted_chipload_mm_tooth": 0.0667,
    "adjusted_feedrate_mm_min": 2122.0
  }
}
```

---

## End-to-End Composable Workflow Recipes

### 1. Isolated Config & Pure-2D Project Authoring to Verified G-Code

Isolate custom posts/tools with CHIPCUTTER_CONFIG_DIR, bootstrap a Pure-2D Aluminum 6061-T6 plate, add parametric sketches & Auto-Derived tool presets, gate physics, simulate in Tri-Dexel, and build G-code.

```bash
export WORK=/tmp/chipcutter_2d_recipe
rm -rf "$WORK" && mkdir -p "$WORK/config" "$WORK/job"
export CHIPCUTTER_CONFIG_DIR="$WORK/config"
PROJECT="$WORK/job/plate.chip.toml"

chipcutter posts clone grbl shop_grbl --name "Shop GRBL" --json > /dev/null
chipcutter project new "$PROJECT" --name "Sensor Plate" --pure-2d \
  --machine voron-cascade --material aluminum-6061-t6 \
  --stock-x 120 --stock-y 70 --stock-z 8 --json > /dev/null
chipcutter tools add --project "$PROJECT" --id t_3mm --number 10 \
  --name "3mm 3FL Flat" --type flat --diameter 3.0 --flutes 3 \
  --flute-length 12 --stickout 16 --json > /dev/null
chipcutter tools preset add --project "$PROJECT" --tool t_3mm \
  --material-id aluminum-6061-t6 --derive --machine voron-cascade --json > /dev/null

chipcutter setup set-wcs "$PROJECT" --setup 0 --origin stock-box-point --anchor top-center --slot g54 --json > /dev/null
chipcutter setup set-post "$PROJECT" --setup 0 --post shop_grbl --json > /dev/null
chipcutter workholding add-spoilboard "$PROJECT" --setup 0 --name "MDF Spoilboard" --json > /dev/null

chipcutter sketch create "$PROJECT" --setup 0 --id sk_plate --name "Plate Outline" --plane-ref stock-top --cut-depth 8.0 --json > /dev/null
chipcutter sketch add-rect "$PROJECT" --sketch sk_plate --id e_outer --sub-layer OUTER --width 90 --height 48 --corner-radius 5 --json > /dev/null

chipcutter op add "$PROJECT" --setup 0 --id op_profile --name "Outer Profile" \
  --strategy contour-2d --tool t_3mm --preset auto \
  --top stock_top --bottom stock_bottom --stepdown 2.0 --multiple-depths true \
  --tabs-count 4 --tabs-width 8.0 --tabs-height 2.5 --json > /dev/null
chipcutter op select "$PROJECT" --op op_profile --sketches "sk_plate:OUTER" --json > /dev/null

chipcutter validate "$PROJECT" --physics --strict-physics --json > /dev/null
chipcutter simulate "$PROJECT" --all-setups --engine tri-dexel --report "$WORK/job/sim.json" --json > /dev/null
chipcutter build "$PROJECT" -o "$WORK/job/gcode"
```

### 2. 3D STEP Inspection, Reach / Advisor Physics Gating, & Tri-Dexel Verification

Generate a benchmark STEP solid + project, inspect exact f64 B-Rep bores/faces, audit internal corner radii and physics load, apply automatic safe fixes, and run volumetric Tri-Dexel metrology.

```bash
export WORK=/tmp/chipcutter_step_recipe
rm -rf "$WORK" && mkdir -p "$WORK"

chipcutter generate-sample-step "$WORK/part.step" --cam-torture --project-out "$WORK/part.chip.toml"
chipcutter inspect "$WORK/part.step" --json > "$WORK/inspect.json"
chipcutter measure "$WORK/part.chip.toml" --entities --json > "$WORK/entities.json"
chipcutter reach "$WORK/part.chip.toml" --tool T1 --json > "$WORK/reach.json"

chipcutter advisor check "$WORK/part.chip.toml" --json > "$WORK/advisor.json"
chipcutter advisor fix "$WORK/part.chip.toml" --all -o "$WORK/part_safe.chip.toml" --json > /dev/null
chipcutter validate "$WORK/part_safe.chip.toml" --generate --physics --strict-physics --json > /dev/null

chipcutter generate "$WORK/part_safe.chip.toml" --emit-cl "$WORK/cl_data.json" --json > /dev/null
chipcutter simulate "$WORK/part_safe.chip.toml" --engine tri-dexel --resolution fine \
  --tolerance 0.05 --report "$WORK/sim_report.json" --json > /dev/null
chipcutter build "$WORK/part_safe.chip.toml" -o "$WORK/gcode_linuxcnc" --post linuxcnc
```

### 3. 4th-Axis Rotary Module Fixture & B-Axis Setup Workflow

Configure a cylindrical rotary stock setup along the Y/B axis, attach a built-in 4th-axis rotary chuck + tailstock collision fixture, inspect the resolved rotary envelope, and validate against a 4-axis post.

```bash
export WORK=/tmp/chipcutter_rotary_recipe
rm -rf "$WORK" && mkdir -p "$WORK"
PROJECT="$WORK/rotary_shaft.chip.toml"

chipcutter project new "$PROJECT" --name "4th-Axis B-Axis Shaft" \
  --machine carvera-air --material aluminum-6061-t6 --json > /dev/null
chipcutter setup set-stock "$PROJECT" --setup 0 --mode fixed-cylinder \
  --diameter 25.0 --length 90.0 --axis y --json > /dev/null
chipcutter setup set-rotary "$PROJECT" --setup 0 --mode simultaneous \
  --axis b --axis-letter B --json > /dev/null
chipcutter workholding add-rotary "$PROJECT" --setup 0 \
  --preset carvera-air --chuck 4-jaw --tailstock --json > /dev/null
chipcutter setup set-post "$PROJECT" --setup 0 --post grblhal_4axis --json > /dev/null
chipcutter setup inspect "$PROJECT" --setup 0 --json > "$WORK/setup_inspect.json"
chipcutter validate "$PROJECT" --json
```

### 4. Associative STEP Revision Reload & Portable .chipz Bundle Export

Associatively re-bind CAD faces, edges, and Setup WCS references onto a revised STEP model via GeometricSignature, verify 0 repick failures, and pack a self-contained .chipz archive for shop-floor handoff.

```bash
export WORK=/tmp/chipcutter_reload_recipe
rm -rf "$WORK" && mkdir -p "$WORK/unpacked"

chipcutter reload-step part_v1.chip.toml --step part_v2.step \
  -o "$WORK/part_v2.chip.toml" --json > "$WORK/reload_report.json"
chipcutter validate "$WORK/part_v2.chip.toml" --generate --physics --strict-physics --json > /dev/null
chipcutter bundle pack "$WORK/part_v2.chip.toml" -o "$WORK/part_v2.chipz"
chipcutter bundle unpack "$WORK/part_v2.chipz" -o "$WORK/unpacked"
```

