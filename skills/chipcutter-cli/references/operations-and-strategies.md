# Operations, All 18 CAM Strategies, & Parametric 2D Sketches

Covers all 13 `chipcutter op` subcommands (`list`, `inspect`, `inspect-toolpath`, `add`, `edit`, `select`, `set-tabs`, `materialize-preset`, `suppress`, `unsuppress`, `duplicate`, `remove`, `reorder`) and all 22 `chipcutter sketch` subcommands (`list`, `inspect`, `create`, `edit`, `duplicate`, `remove`, `reorder`, `add-rect`, `add-circle`, `add-slot`, `add-polygon`, `add-polyline`, `add-bolt-circle`, `add-text`, `move-entity`, `set-construction`, `remove-entity`, `duplicate-entity`, `rebuild`, `extract-features`, `transform`, `import-2d`).

---

## 1. Operation Lifecycle (`chipcutter op`)

Operations can be targeted via `--op <sel>` using Operation ID, display name, or 0-based index (paired with `--setup <sel>` when a project has multiple Setups).

```bash
chipcutter op list <project_or_chipz> [--setup <sel>] [--json]
chipcutter op inspect <project_or_chipz> --op <sel> [--setup <sel>] [--json]

# Deep toolpath geometry, Z-levels, stepdown/stepover/cusp, entry modes, rotary envelope, & clearances
chipcutter op inspect-toolpath <project_or_chipz> --op <sel> [--setup <sel>] \
  [--clearances] [--cl-bundle <bundle.cl.json>] [--require-generated] [--json]

chipcutter op add <project> --strategy <kind> \
  [--setup <sel>] [--tool <id|T#|name>] [--config-dir <dir>] \
  [--id <id>] [--name <str>] [OP_PARAM_FLAGS...] [-o <out>] [--json]

chipcutter op edit <project> --op <sel> [--setup <sel>] \
  [--name <str>] [--tool <id|T#|name>] [--config-dir <dir>] [--clear-overrides] \
  [OP_PARAM_FLAGS...] [-o <out>] [--json]

chipcutter op select <project> --op <sel> [--setup <sel>] \
  [--faces <ids>] [--edges <ids>] [--holes <ids>] [--sketches <specs>] \
  [--part-outer-silhouettes [all|part1,part2]] [--reverse] [--side-flip] [--clear] [-o <out>] [--json]

chipcutter op suppress <project> --op <sel> [--setup <sel>] [-o <out>] [--json]
chipcutter op unsuppress <project> --op <sel> [--setup <sel>] [-o <out>] [--json]
chipcutter op duplicate <project> --op <sel> [--setup <sel>] [--name <str>] [-o <out>] [--json]
chipcutter op remove <project> --op <sel> [--setup <sel>] [-o <out>] [--json]
chipcutter op reorder <project> --op <sel> --to <0_based_idx> [--setup <sel>] [-o <out>] [--json]

# Configure holding tabs (automatic count/spacing or manual anchors) on a contour-2d operation
chipcutter op set-tabs <project> --op <sel> [--setup <sel>] \
  [--enabled true|false] [--placement auto|manual] [--count <n>] [--spacing <expr>] \
  [--manual-anchors-json <json|@file.json> | --clear-anchors] [-o <out>] [--json]

# Materialize a physics-derived cutting preset onto the operation's embedded tool & clear feed overrides
chipcutter op materialize-preset <project> --op <sel> [--setup <sel>] \
  [--max-spindle-rpm <rpm>] [--config-dir <dir>] [-o <out>] [--json]
```

> Mutating operations (`edit`, `duplicate`, `remove`, `reorder`) automatically propagate `Dirty` invalidation to downstream Rest Machining operations in the Setup DAG.

---

## 2. All 18 CAM Strategies (`+ adaptive-2d`)

Pass `--strategy <slug>` to `op add` (hyphens or underscores accepted):

| Category | Strategy Slug (`--strategy`) | Aliases | Compatible Cutters | Typical Selections |
|---|---|---|---|---|
| **2.5D Milling** | `facing` | `face` | Flat, Bull-Nose, Face Mill | Optional (defaults to Stock Box; or planar faces / sketch regions) |
| **2.5D Milling** | `contour-2d` | `contour`, `profile` | Flat, Bull-Nose, Ball, Face Mill | Closed loops (`--edges`), planar faces, sketch regions/entities |
| **2.5D Milling** | `pocket-2d` | `pocket` | Flat, Bull-Nose, Ball | Planar pocket floor faces, sketch regions |
| **2.5D Milling** | `adaptive-2d` | `adaptive_2d` | Flat, Bull-Nose, Ball | Creates `pocket_2d` pre-configured with `PocketStrategyKind::Adaptive` |
| **Holemaking** | `drill-bore` | `drill`, `bore`, `helical_bore` | Twist Drill / Chamfer (drill); Flat / Bull-Nose (helical bore) | Cylindrical hole faces (`--holes`), sketch circles / bolt circles |
| **Holemaking** | `thread-mill` | `thread` | Thread Mill | Cylindrical hole faces (`--holes`) or sketch circles |
| **Edge / Engraving** | `chamfer-trace` | `chamfer`, `trace` | Chamfer Mill; Flat/Bull/Ball (trace) | 3D edges, sketch entities/text (e.g. Hershey single-line) |
| **Artistic / Sign** | `vcarve` | `v_carve` | Chamfer / V-Bit (`10°–160°`) + optional Flat clearance tool | Sketch regions / outline text (`sketch add-text --font outline`) |
| **3D Roughing** | `adaptive-3d` | `adaptive_3d` | Flat, Bull-Nose, Ball | Optional boundary (defaults to Stock/Silhouette) |
| **3D Rough/Finish** | `waterline-3d` | `waterline` | Flat, Bull-Nose, Ball | Steep walls / Z-level contours; optional boundary |
| **3D Finishing** | `parallel-3d` | `parallel` | Ball, Bull-Nose, Flat, Chamfer | Shallow/3D surfaces; optional boundary |
| **3D Finishing** | `scallop-3d` | `scallop` | Ball, Bull-Nose, Flat | Constant-cusp 3D finishing; optional boundary |
| **3D Finishing** | `pencil-3d` | `pencil` | Ball, Bull-Nose, Flat, Chamfer | Concave fillet / corner cleanup |
| **3D Deburr** | `deburr-3d` | `deburr` | Ball, Chamfer, Lollipop | 3D sharp edges / rims |
| **Undercuts** | `slot-undercut` | `slot`, `t_slot`, `keyway` | Slot Mill (T-slot), Flat | T-slot / keyway geometry (verify with `--engine tri-dexel`) |
| **Undercuts** | `dovetail` | — | Dovetail Cutter | Dovetail overhang profiles (verify with `--engine tri-dexel`) |
| **Undercuts** | `undercut-3d` | `lollipop` | Lollipop Endmill | Freeform 3D overhang grooves (verify with `--engine tri-dexel`) |
| **4th-Axis Rotary** | `rotary-2linear` | `rotary_2_linear` | Flat, Bull-Nose, Ball, Chamfer | Indexed/axial rotary profiling (`setup set-rotary --mode 2-linear|simultaneous`) |
| **4th-Axis Rotary** | `rotary-4axis-sim` | `rotary_4axis` | Flat, Bull-Nose, Ball, Chamfer | Simultaneous 4-axis continuous surfacing (`G93` inverse-time) |

---

## 3. Shared `OP_PARAM_FLAGS` & JSON Patching (`op add` / `op edit`)

### Presets, Heights, & Feeds/Speeds
| Flag | Syntax / Notes |
|---|---|
| `--preset <id\|auto\|none>` | Select a tool preset ID, `auto` / `__auto_material__` (dynamic physics-derived), or `none`. |
| `--clearance`, `--retract`, `--feed-height`, `--top`, `--bottom` | Compact height spec: `<ref>`, `<ref>+<expr>`, `<ref>-<expr>`, or `<ref>:<expr>`. Valid `<ref>`: `from_selection`, `stock_top`, `stock_bottom`, `model_top`, `model_bottom`, `wcs_origin`, `setup_clearance`, `setup_retract`, `operation_top`. |
| `--stepdown <expr>`, `--multiple-depths <bool>`, `--stepover <expr>` | Axial stepdown (expressions like `tool_d * 0.5` allowed), multi-depth toggle, strategy stepover / adaptive `optimal_load`. |
| `--stock-radial <expr>`, `--stock-axial <expr>` | Radial & axial stock-to-leave (`mm` or expression; negative allowed for oversize). |
| `--rpm <f64>`, `--feed <mm_min>`, `--plunge-feed <mm_min>` | Per-operation overrides (clear with `op edit --clear-overrides`). |

### Boundaries, Tabs, Rest Machining, Feed Optimization, & Rotary
| Flag | Values / Notes |
|---|---|
| `--boundary-mode <mode>` | `stock`, `model-box`, `silhouette`, `selected` (3D & Facing strategies). |
| `--tool-containment <mode>` | `center`, `inside`, `outside` (+ `--boundary-offset <expr>`). |
| `--tabs-count <n>`, `--tabs-width <expr>`, `--tabs-height <expr>`, `--tabs-shape <triangular\|rectangular>`, `--shared-tabs [bool]`, `--shared-tab-max-gap <expr>` | Holding tabs and synchronized shared holding bridges between closely spaced nested contours for `contour-2d` (`--tabs-count 0` disables). |
| `--rest-mode <disabled\|prev-tool\|preceding>` | Rest machining (`--rest-prev-dia`, `--rest-prev-stock` for `prev-tool`; `--rest-sources <op_ids>` for `preceding`). |
| `--feed-opt <bool>`, `--feed-opt-min-frac <0.05..1.0>`, `--feed-opt-chip-thinning <bool>` | Engagement-aware corner slowdown & constant-chipload boost. |
| `--rotary-mode <none\|indexed\|wrap>`, `--rotary-angle <deg>`, `--wrap-radius <expr>` | Operation-level 3+1 indexed angle or cylindrical 2D-to-rotary wrap. |

### Full-Parity Deep JSON Patches (Inline or `@file.json`)
Any strategy-specific, passes, linking, or height field can be deep-merged via:
- **`--params-json '<json>'`** (or `@params.json`) — merges into `Operation.strategy` (preserve or omit `strategy_kind`; deep-merged key-by-key!).
- **`--passes-json '<json>'`** — merges into `Operation.passes`.
- **`--linking-json '<json>'`** — merges into `Operation.linking` (ramping, lead-in/lead-out, helical entry, keep-tool-down).
- **`--heights-json '<json>'`** — merges into `Operation.heights` (explicit `--top`/`--bottom`/etc. flags take precedence).

> **Tip:** Run `chipcutter op inspect <proj> --op <id> --json` first to see the exact serialized field names for a strategy before crafting a `--params-json` or `--linking-json` patch.

### Geometry Selection Specs (`op select --sketches`)
- `<sketch_id>` — entire sketch layer (`SketchLayerAll`).
- `<sketch_id>:<sub_layer>` — specific DXF/SVG or authored sub-layer.
- `<sketch_id>/region/<region_id>` — single closed planar region (run `sketch rebuild` after adding entities).
- `<sketch_id>/entity/<entity_id>` — single entity (curve, circle, bolt circle, text).
- `<sketch_id>/<item_id>` — resolves region ID first, then entity ID.

---

## 4. Parametric 2D Sketch Layers (`chipcutter sketch`)

Create sketches anchored either to a Setup XY plane (`--anchor setup-xy --plane-ref stock-top|model-top|stock-bottom|wcs-origin`) or to a 3D B-Rep planar face (`--anchor planar-face --face <face_id> --origin-mode face-centroid|setup-wcs-projected`).

```bash
chipcutter sketch list <project_or_chipz> [--json]
chipcutter sketch inspect <project_or_chipz> --sketch <sel> [--setup <sel>] [--measure-pair <a,b>] [--json]

chipcutter sketch create <project> --name <str> --setup <sel> \
  [--id <id>] [--anchor setup-xy|planar-face] [--plane-ref stock-top|model-top|stock-bottom|wcs-origin] \
  [--face <face_id>] [--origin-mode face-centroid|setup-wcs-projected] [--clock-deg 0] \
  [--z-offset 0] [--cut-depth 6.0] [-o <out>] [--json]

chipcutter sketch edit <project> --sketch <sel> \
  [--name <str>] [--visible true|false] [--cut-depth <expr>] \
  [--anchor setup-xy|planar-face] [--setup <sel>] [--plane-ref <ref>] [--face <face_id>] \
  [--origin-mode <mode>] [--clock-deg <deg>] [--z-offset <expr>] [-o <out>] [--json]

chipcutter sketch duplicate <project> --sketch <sel> [-o <out>] [--json]
chipcutter sketch remove <project> --sketch <sel> [-o <out>] [--json]
chipcutter sketch reorder <project> --sketch <sel> --to <0_based_idx> [-o <out>] [--json]
```

### Sketch Primitives & Typography
All `add-*` commands take `--sketch <sel>`, optional `--id`, `--name`, `--sub-layer`, `--construction`, `-o <out>`, `--json`, and accept numeric mm or symbolic expressions (`stock_x`, `stock_y`, `tool_d`, etc.):

- **`sketch add-rect`**: `--width <expr> --height <expr> [--anchor center|front-left] [--x 0] [--y 0] [--corner-radius 0] [--rotation 0]`
- **`sketch add-circle`**: `--diameter <expr> [--x 0] [--y 0]`
- **`sketch add-slot`**: `--length <expr> --width <expr> [--mode center-to-center|overall-length] [--x 0] [--y 0] [--angle 0]`
- **`sketch add-polygon`**: `--diameter <expr> [--sides 6] [--sizing across-flats|circumscribed|inscribed] [--x 0] [--y 0] [--corner-radius 0] [--rotation 0]`
- **`sketch add-polyline`**: `--points "x0,y0;x1,y1;..." [--closed]` or `--polyline-json <json|@file>` (+ `--translate-x`, `--translate-y`, `--scale`, `--rotation`)
- **`sketch add-bolt-circle`**: `--bcd <expr> --hole-diameter <expr> [--count 6] [--start-angle 0] [--x 0] [--y 0]`
- **`sketch add-text`**: `--text <str> [--font outline|hershey|hershey-simplex|hershey-duplex|hershey-mono|hershey-script|@font.ttf] [--height 12.0] [--x 0] [--y 0] [--h-align left|center|right] [--v-align baseline|middle|top] [--spacing 0] [--line-spacing 1.35] [--rotation 0] [--mirror-x]`

### Editing, Rebuilding, & Extracting Features
```bash
chipcutter sketch move-entity <project> --sketch <sel> --entity <id|name|idx> \
  [--dx <mm>] [--dy <mm>] [--to-x <expr>] [--to-y <expr>] [--to-slot <idx>] [-o <out>] [--json]

chipcutter sketch set-construction <project> --sketch <sel> --entity <sel> --value true|false [-o <out>] [--json]
chipcutter sketch remove-entity <project> --sketch <sel> --entity <sel> [-o <out>] [--json]
chipcutter sketch duplicate-entity <project> --sketch <sel> --entity <sel> [-o <out>] [--json]
chipcutter sketch transform <project> --sketch <sel> [--scale <f64>] [--fit-width <mm>] [--fit-height <mm>] [--dx <mm>] [--dy <mm>] [--rotate <deg>] [--anchor group-center|origin] [--center-origin] [-o <out>] [--json]
chipcutter sketch import-2d <project> --input <file.dxf|svg> [--setup <sel>] [--name <str>] [--units auto|auto_in|mm|in|cm] [--scale <f64>] [--fit-width <mm>] [--fit-height <mm>] [--center-origin] [--rotate <deg>] [-o <out>] [--json]
chipcutter sketch rebuild <project> [--sketch <sel>] [-o <out>] [--json]
chipcutter sketch extract-features <project_or_chipz> --sketch <sel> [--setup <sel>] [--sub-layer <name>] [--json]
```
