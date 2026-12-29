# Project Lifecycle, CAD/Mesh/2D Import, & Bundles

Covers: `project` (`new`, `info`, `set-properties`, `swap-machine`, `add-model`, `list-models`, `edit-model`, `remove-model`, `save`), `inspect`, `import-mesh`, `import-2d`, `transform-model`, `reload-step`, `bundle` (`pack`, `unpack`), and `generate-sample-step`.

All commands that inspect or mutate `.chip.toml` files support `--json` (where listed) and `-o, --output <path>` to write to a new file instead of overwriting in place. Read-only inspection commands accept both `.chip.toml` and `.chipz` archives.

---

## 1. `chipcutter inspect`

Inspects a 3D STEP (`.step`/`.stp`), triangle mesh (`.stl`/`.obj`/`.3mf`), or 2D vector (`.dxf`/`.svg`) file before creating a project.

```bash
chipcutter inspect <path> [OPTIONS]
```

| Flag | Default | Description |
|---|---|---|
| `--units <mm\|in>` | `mm` | Display unit for human-readable dimensions. |
| `--mesh-units <unit>` | `auto` | Unit override for `.stl`/`.obj`/`.3mf`: `auto`, `mm`, `in`, `cm`, `m`, `ft`, `um`. |
| `--svg-dpi <f64>` | `96.0` | Unitless SVG pixel DPI (`96` CSS/Inkscape, `72` Illustrator, `90` legacy Inkscape). |
| `--join-tol <mm>` | `0.05` | Endpoint gap-healing join tolerance for DXF/SVG (`0.0` disables healing). |
| `--topology` | `false` | Include per-face B-Rep topology details (surface kind, area, outward normals, inner loops, periodic seam closure). |
| `--expand <mode>:<face_id>` | — | Preview assistive B-Rep topology expansion from a seed face (`coplanar`, `tangent_chain`, `coaxial_holes`, `pocket_walls`, or `all`). |
| `--json` | `false` | Emit structured JSON (`kind`: `"step"`, `"mesh"`, or `"vector_2d"`, including canonical `cad_report`). |

---

## 2. `chipcutter project`

### `project new`
Creates a new schema v3 `.chip.toml` project (3D or Pure-2D sheet) seeded with starter or machine tools.

```bash
chipcutter project new <output.chip.toml> [OPTIONS]
```

| Flag | Default | Description |
|---|---|---|
| `--name <str>` | file stem | Project display name. |
| `--units <mm\|in>` | `mm` | Display units. |
| `--machine <id\|path>` | — | Target CNC machine ID or `.machine.toml` path (embeds machine tools & post defaults). |
| `--config-dir <dir>` | — | Custom user config root for custom machine lookup. |
| `--material <id\|name>` | — | Workpiece material ID (e.g. `aluminum-6061-t6`, `brass-c360`, `mild-steel-1018`). |
| `--pure-2d` | `false` | Initialize a Pure-2D sheet job (`models = []`). |
| `--stock-x <mm>`, `--stock-y <mm>`, `--stock-z <mm>` | `12.0` Z for `--pure-2d` | Explicit FixedBox stock dimensions (`--stock-x` + `--stock-y` creates `FixedBox` stock). |
| `--json` | `false` | Emit structured JSON summary. |

### `project info`
Inspects normalized project metadata: schema version, machine, material, `preset_match_summary`, models, sketches, keep-outs, tools, and setups.

```bash
chipcutter project info <project.chip.toml|bundle.chipz> [--json]
```

### `project set-properties`
Updates project name, display units, machine association, or workpiece material.

```bash
chipcutter project set-properties <project> [OPTIONS]
```

| Flag | Description |
|---|---|
| `--name <str>` | Update project display name. |
| `--units <mm\|in>` | Update display units. |
| `--machine <id\|path>` | Associate project with a machine ID or `.machine.toml` path. |
| `--sync-setups` | Also sync Setup post-processor profiles & rotary chuck defaults when `--machine` is given. |
| `--config-dir <dir>` | Custom user config root for machine lookup. |
| `--material <id\|name>` | Set project workpiece material ID (or custom material name). |
| `--apply-presets` | Auto-match cutting presets across existing operations for the project material (preserving manual overrides). |
| `-o, --output <path>` | Output `.chip.toml` path (in-place if omitted). |
| `--json` | Emit structured JSON summary. |

### `project swap-machine`
Previews (`--dry-run`) or atomically applies a machine switch with compatible tool replacement and optional unused-tool pruning.

```bash
chipcutter project swap-machine <project> --machine <id|path> [OPTIONS]
```

Flags: `--config-dir <dir>`, `--no-sync-setups`, `--prune-unused`, `--dry-run`, `-o, --output <path>`, `--json`.

### `project add-model`, `project list-models`, `project edit-model`, & `project remove-model`
Attach, list (with transforms and per-body STEP summaries), edit metadata (`role` / `mesh-units`), or remove 3D STEP/STL/OBJ/3MF models (`--role part` or `--role fixture`).

```bash
chipcutter project add-model <project> <model_path> \
  [--id <model_id>] [--role part|fixture] [--mesh-units auto|mm|in|cm|m|ft|um] \
  [-o <output>] [--json]

chipcutter project list-models <project_or_chipz> [--json]

chipcutter project edit-model <project> --id <model_id|index> \
  [--role part|fixture] [--mesh-units auto|none|mm|in|cm|m|ft|um] [-o <output>] [--json]

chipcutter project remove-model <project> --id <model_id> [-o <output>] [--json]
```

### `project save`
Deterministically re-serializes a project (and losslessly migrates schema v1/v2 projects to schema v3).

```bash
chipcutter project save <project_or_chipz> [-o <output.chip.toml>] [--json]
```

---

## 3. Direct Importers (`import-mesh` & `import-2d`)

### `chipcutter import-mesh`
Imports a `.stl`, `.obj`, or `.3mf` mesh directly into a new schema v3 `.chip.toml` project.

```bash
chipcutter import-mesh <input.stl|obj|3mf> -o <output.chip.toml> [OPTIONS]
```

| Flag | Default | Description |
|---|---|---|
| `--mesh-units <unit>` | `auto` | `auto`, `mm`, `in`, `cm`, `m`, `ft`, `um`. |
| `--rot-x`, `--rot-y`, `--rot-z <deg>` | `0.0` | Euler XYZ rotation (negative angles supported). |
| `--scale <f64>` | `1.0` | Uniform scale factor. |
| `--y-up-to-z-up` | `false` | Convert Y-up mesh to Z-up (`+90°` around X). |
| `--center-xy` | `false` | Center transformed mesh XY bounds on `(0, 0)`. |
| `--drop-z0` | `false` | Drop mesh bottom (`min Z`) to `Z = 0`. |

### `chipcutter import-2d`
Imports a `.dxf` or `.svg` file into a new Pure-2D `.chip.toml` project, or appends a `SketchLayer` to an existing `--project`.

```bash
chipcutter import-2d <input.dxf|svg> -o <output.chip.toml> [OPTIONS]
```

| Flag | Default | Description |
|---|---|---|
| `--project <existing.chip.toml>` | — | Append the imported `SketchLayer` onto an existing project instead of creating a new Pure-2D job. |
| `--units <mode>` | `auto` | `auto`, `auto_in`, `mm`, `in`, `cm`. |
| `--svg-dpi <f64>` | `96.0` | Unitless SVG pixel DPI. |
| `--join-tol <mm>` | `0.05` | Gap-healing join tolerance. |
| `--thickness <mm>` | `6.0` | Sheet Z thickness when creating a new Pure-2D project. |

---

## 4. `chipcutter transform-model`

Non-destructively transforms the primary 3D model (`ModelEntry.transform` project-wide, or rigid `Setup.model_transform` when `--setup` is given).

```bash
chipcutter transform-model <project> [OPTIONS]
```

| Flag | Description |
|---|---|
| `--setup <sel>` | Target a single Setup's rigid `Setup.model_transform` instead of project-wide `ModelEntry.transform` (rejects scaling flags). |
| `--rot-x`, `--rot-y`, `--rot-z <deg>` | Set Euler rotation angles (`deg`). |
| `--scale <f64>` / `--scale-x`, `--scale-y`, `--scale-z <f64>` | Uniform or per-axis scale (project-wide only). |
| `--fit-size-x`, `--fit-size-y`, `--fit-size-z <mm>` | Uniformly scale to exact span along X, Y, or Z (project-wide only). |
| `--move-x`, `--move-y`, `--move-z <mm>` | Set XYZ translation (`mm`). |
| `--y-up-to-z-up` | Apply `+90°` X world rotation around model center. |
| `--center-xy`, `--drop-z0`, `--align-top-z0` | Snap transformed bounds to XY center / `Z=0` bottom / `Z=0` top. |
| `--reset` | Reset transform to identity before applying other flags. |
| `-o, --output <path>` | Output `.chip.toml` path (in-place if omitted). |

> **Decision Rule (`ModelEntry.transform` vs `Setup.model_transform`):** Use project-wide `transform-model` (no `--setup`) only to fix raw CAD orientation/scale once for the entire project (e.g. Y-up STL to Z-up). For flipping or tilting the part differently between Op 1 and Op 2, use [`setup set-model-pose`](setups-wcs-stock.md#3-setup-set-model-pose) (or `transform-model --setup <id>`) so upstream setups stay untouched.

---

## 5. `chipcutter reload-step`

Reloads a revised STEP file into a `.chip.toml` project and associatively re-binds face/edge/hole selections using `GeometricSignature` matching.

```bash
chipcutter reload-step <project> [--step <revised.step>] [-o <output.chip.toml>] [--allow-needs-repick] [--json]
```

- Exits `0` if every active operation re-bound cleanly (or `--allow-needs-repick` was passed).
- Exits `1` if any operation entered `NeedsRepick` or any Setup WCS warning was raised. Inspect `operation_outcomes` in `--json`, then re-bind affected operations with `op select --clear ...` (see [json-schemas-and-recipes.md](json-schemas-and-recipes.md)).

---

## 6. `chipcutter bundle` (`pack` & `unpack`)

Packages a `.chip.toml` project together with its referenced models, vectors, and custom `.post.toml` files into a single portable `.chipz` archive (with zip-slip & external-asset guardrails).

```bash
chipcutter bundle pack <project.chip.toml> -o <archive.chipz> [--allow-external-assets]
chipcutter bundle unpack <archive.chipz> -o <output_dir>
```

---

## 7. `chipcutter generate-sample-step`

Writes built-in programmatic sample assets (and optional seeded `.chip.toml` projects + companion fixture assets) for testing, prototyping, or benchmarks.

```bash
chipcutter generate-sample-step <output_asset_path> [OPTIONS]
```

| Flag | Description |
|---|---|
| `--multi-feature` | Multi-feature bracket (blind pocket/hole + 4 mounting holes). |
| `--tilted` | Tilted multi-feature bracket (`30° X / 25° Z`) for WCS alignment tests. |
| `--cam-torture` | CAM torture block (island pocket, open step, wide bore, 45° bevel). |
| `--undercut-block` | Undercut & 3D Deburr block (M8 T-slot, 60° dovetail, lollipop groove, 3D rims). |
| `--revision-v1` / `--revision-v2` | Associative STEP reload revision pair. |
| `--tutorial <slug>` | Tutorial catalog sample: `01-facing`, `02-contour`, `03-pocket`, `04-drill-bore`, `05-adaptive-rest`, `06-chamfer-trace`, `07-vcarve-medial`, `07-vcarve-inlay`, `08-3d-adaptive-waterline`, `08-mesh-surfacing`, `08-bracket-3mf`, `09-3d-surface-finishing`, `09-rotary-shaft`, `09-rotary-wrap`, `10-rotary-wrap`, `10-rotary-axial`, `10-simultaneous-4axis`, `11-indexed-step`, `11-indexed-shaft`, `12-simultaneous-4axis`, `13-pure2d-dxf`, `13-pure2d-svg`, `14-reload-v1`, `14-reload-v2`, `16-orient-stl`, `16-orient-step`, `18-thread-milling`, `20-feed-opt`, `21-deburr-boss`, `21-deburr-flange`, `22-undercut-block`. |
| `--project-out <path.chip.toml>` | Also emit a seeded `.chip.toml` project referencing the asset. |
| `--empty-project` | Combined with `--tutorial` + `--project-out`, emit a 0-operation starter (Stock & WCS only). |
| `--machine <id>` | Record target CNC machine definition ID on the generated project. |
