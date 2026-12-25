# Setups, Stock, WCS, Model Pose, & 4th-Axis Rotary

Covers all 19 `chipcutter setup` subcommands: `list`, `inspect`, `list-parts`, `add`, `duplicate`, `remove`, `reorder`, `rename`, `set-stock`, `set-wcs`, `set-model-pose`, `set-part-pose`, `arrange-parts`, `align-parts`, `pattern-parts`, `nest-sheet`, `set-rotary`, `set-post`, and `set-target-bodies`.

Setups can be targeted via `--setup <sel>` using a 0-based index (`0`), Setup ID (`setup_1`), or Setup name (`"Setup 1"`). Omitting `--setup` defaults to Setup 0 where optional. Every mutating subcommand accepts `-o, --output <path>` and `--json`.

---

## 1. Setup Lifecycle (`list`, `inspect`, `add`, `duplicate`, `remove`, `reorder`, `rename`)

```bash
chipcutter setup list <project_or_chipz> [--json]
chipcutter setup inspect <project_or_chipz> [--setup <sel>] [--json]
chipcutter setup list-parts <project_or_chipz> [--setup <sel>] [--json]

chipcutter setup add <project> \
  [--name <str>] [--id <id>] [--wcs-slot g54..g59|g59.1..g59.3|default] \
  [--post <profile_id>] [-o <out>] [--json]

chipcutter setup duplicate <project> [--setup <sel>] [--name <str>] [-o <out>] [--json]
chipcutter setup remove <project> --setup <sel> [-o <out>] [--json]
chipcutter setup reorder <project> --setup <sel> --to <0_based_idx> [-o <out>] [--json]
chipcutter setup rename <project> --setup <sel> --name <new_name> [-o <out>] [--json]
```

> **`setup inspect --json`** is the primary ground-truth command for verifying resolved WCS origin/axes (`wcs_frame`), raw stock bounds (`stock_aabb_wcs`), oriented stock frame (`stock_frame_wcs`), cylindrical envelope (`stock_cylinder`), posed part bounds (`model_aabb_wcs`), `clearance_z_wcs`, `retract_z_wcs`, `rotary_envelope`, `probed_pin_datum`, and `fixture_plates`.

---

## 2. `setup set-stock`

Configures raw stock geometry (`relative-box`, `fixed-box`, `relative-cylinder`, `fixed-cylinder`), multi-setup volumetric carryover, and arbitrary 3D stock orientation (`Setup.stock_transform`).

```bash
chipcutter setup set-stock <project> [--setup <sel>] [OPTIONS]
```

### Stock Geometry Flags

| Flag | Applicable Mode(s) | Description |
|---|---|---|
| `--mode <mode>` | All | `relative-box`, `fixed-box`, `relative-cylinder`, `fixed-cylinder`. |
| `--side-x <expr>`, `--side-y <expr>` | `relative-box` | Symmetric `+X/-X` and `+Y/-Y` side allowance (`mm` or expression). |
| `--side-neg-x <expr>`, `--side-neg-y <expr>` | `relative-box` | Asymmetric `-X` / `-Y` allowance (disables `symmetric_xy`). |
| `--top-offset <expr>`, `--bottom-offset <expr>` | `relative-box`, `relative-cylinder` | Top / bottom Z (or axial) stock allowance. |
| `--sheet-thickness <expr>` | `relative-box` | Nominal Z sheet thickness for Pure-2D jobs. |
| `--round-increment <mm>` | `relative-box` | Round-up stock increment (`0` disables rounding). |
| `--x <expr>`, `--y <expr>`, `--z <expr>` | `fixed-box` | Explicit FixedBox X/Y/Z dimensions. |
| `--xy-align <center\|front-left>` | `fixed-box` | XY alignment of FixedBox relative to part. |
| `--xy-dx <expr>`, `--xy-dy <expr>` | `fixed-box` | Offsets when `--xy-align front-left`. |
| `--z-align <top\|bottom\|center>` | `fixed-box` | Z alignment of FixedBox relative to part. |
| `--z-allowance <expr>` | `fixed-box` | Z allowance for `--z-align top` or `bottom`. |
| `--axis <x\|y\|z>` | `relative-cylinder`, `fixed-cylinder` | Cylindrical stock centerline axis. |
| `--radial-offset <expr>` | `relative-cylinder` | Extra radius around part bounding cylinder. |
| `--diameter <expr>`, `--length <expr>` | `fixed-cylinder` | Explicit cylinder OD and axial length. |
| `--axial-top-offset <expr>` | `fixed-cylinder` | Axial top allowance. |
| `--carryover-from <setup_id\|none>` | All | Carry over machined volumetric stock from an upstream Setup (`none` clears). |

### Oriented Stock Transform Flags (`Setup.stock_transform`)

Rotate or shift stock independently of the CAD model (e.g., tilted raw billet, diagonal bar stock, or mitered blank):

| Flag | Description |
|---|---|
| `--rot-x`, `--rot-y`, `--rot-z <deg>` | Euler rotation about nominal stock center in Setup WCS. |
| `--rot-axis <x,y,z>` + `--rot-angle <deg>` | Arbitrary 3D axis-angle rotation in Setup WCS. |
| `--move-x`, `--move-y`, `--move-z <mm>` | Stock translation in Setup WCS. |
| `--reset-transform` | Reset `Setup.stock_transform` to identity before applying other transform flags. |

> **Important:** When `stock_transform.has_xy_tilt == true` (non-zero X/Y tilt) or `carryover_from_setup_id` is set, always verify with `chipcutter simulate --engine tri-dexel` (and `--all-setups` for carryover).

---

## 3. `setup set-model-pose`

Independently orients and positions the 3D CAD model for a **single Setup** via a rigid SE(3) pose (`Setup.model_transform`, rotation + translation only — never scales the part).

```bash
chipcutter setup set-model-pose <project> [--setup <sel>] [OPTIONS]
```

| Flag | Description |
|---|---|
| `--rot-x`, `--rot-y`, `--rot-z <deg>` | Set Euler XYZ rotation (`deg`). |
| `--rot-axis <x,y,z>` + `--rot-angle <deg>` | Arbitrary 3D axis-angle rotation (`deg`). |
| `--move-x`, `--move-y`, `--move-z <mm>` | Set XYZ translation (`mm`). |
| `--y-up-to-z-up` | Apply `+90°` X rotation around posed model center. |
| `--center-xy` | Center posed XY bounds on `(0, 0)`. |
| `--drop-z0` / `--align-top-z0` | Snap posed bottom (`min Z`) or top (`max Z`) to `Z = 0` (mutually exclusive). |
| `--reset` | Reset per-Setup model pose to identity before applying other flags. |

Use `setup set-model-pose` for Op-2 flips (e.g. `--rot-x 180`), standing a bracket on its side for side-face drilling, or angling a part in a sine vise without affecting Op-1 selections or WCS.

### `setup set-part-pose`
Independently includes/excludes, mirrors (`--mirror-x`/`--mirror-y`), or positions a single part model (`<model_id>`), STEP solid body (`<model_id>:<body_index>`), or patterned/mirrored instance (`<model_id>[:<body_index>]#<instance_id>`) inside a Setup without disturbing sibling parts or bodies:

```bash
chipcutter setup set-part-pose <project> --part <model_id[:body_idx][#instance_id]> [--setup <sel>] \
  [--include | --exclude] [--mirror-x [true|false]] [--mirror-y [true|false]] \
  [--translate X,Y,Z] [--rotate RX,RY,RZ] \
  [--move-x/y/z <mm>] [--rot-x/y/z <deg>] [--rot-axis X,Y,Z --rot-angle <deg>] \
  [--y-up-to-z-up] [--lay-flat-face <face_id>] [--center-xy] \
  [--drop-z0 | --align-top-z0] [--reset] [-o <out>] [--json]
```

### `setup arrange-parts`
Arranges included (or selected) parts in a Setup along a linear `+X` row (`--mode linear-x`), linear `+Y` column (`--mode linear-y`), or a wrapped 2D XY grid (`--mode grid-xy --max-row-width <mm>`) with explicit spacing and Z grounding (`--ground-z zero|stock-bottom|<mm>`):

```bash
chipcutter setup arrange-parts <project> [--setup <sel>] \
  [--mode linear-x|linear-y|grid-xy] [--gap <mm>] [--max-row-width <mm>] \
  [--ground-z zero|stock-bottom|<mm>] [--parts <p1,p2,...>] [-o <out>] [--json]
```

### `setup align-parts`
Aligns selected (or all included) parts in a Setup to a shared reference plane (`bottoms`, `tops`, `center-x`, `center-y`) without disturbing non-selected parts:

```bash
chipcutter setup align-parts <project> --align <bottoms|tops|center-x|center-y> \
  [--setup <sel>] [--reference <model_id[:body_idx][#instance_id]>] [--parts <p1,p2,...>] [-o <out>] [--json]
```

### `setup pattern-parts`
Creates, updates, or clears parametric patterned part instances (`rect` 2D grid, `polar` circular array, or `mirror` across YZ/XZ plane) without duplicating CAD files:

```bash
chipcutter setup pattern-parts <project> --mode <rect|polar|mirror|clear> [--setup <sel>] \
  [--source-part <model_id[:body_idx][#instance_id]>] [--pattern-id <id>] \
  [--count-x <n> --count-y <n> --spacing-x <mm> --spacing-y <mm> [--alternating-mirror-x]] \
  [--count <n> [--center X,Y] [--radius <mm>] [--start-angle <deg>] [--sweep-deg <deg> | --step-angle <deg>] [--rotate-instances [true|false]]] \
  [--mirror-plane <yz|xz|x|y> [--offset <mm>] [--keep-original [true|false]]] \
  [--clear] [-o <out>] [--json]
```

### `setup nest-sheet`
Deterministically nests 3D part models and requested instance quantities onto a fixed 2D sheet using true-shape silhouettes, tool-diameter spacing, border margin, grain-direction rotation rules (`locked`, `parallel`, `orthogonal`, `free`), optional X-mirroring, optional `FixedBox` stock synchronization, and structured utilization/overflow reporting:

```bash
chipcutter setup nest-sheet <project> --sheet-width <mm> --sheet-height <mm> [--setup <sel>] \
  [--margin <mm>] [--part-spacing <mm>] [--tool-diameter <mm>] \
  [--grain <locked|parallel|orthogonal|free>] [--angle-step <deg>] [--allow-mirror] \
  [--qty <PART_SELECTOR=N> ...] [--sync-stock] [-o <out>] [--json]
```

---

## 4. `setup set-wcs`

Configures WCS origin mode, 27-point box anchor, CAD feature origin, fixture-plate probed datum pin, orientation alignment, axis flips, Z clocking, and work offset slot (`G54`–`G59.3`).

```bash
chipcutter setup set-wcs <project> [--setup <sel>] [OPTIONS]
```

| Flag | Values / Syntax | Description |
|---|---|---|
| `--origin <mode>` | `stock-box-point`, `model-box-point`, `selected-feature`, `fixture-pin` | WCS origin placement mode. |
| `--anchor <pt>` | `top-front-left`, `top-center`, `bottom-front-left`, `bottom-center`, `volumetric-center`, or `min\|center\|max,min\|center\|max,min\|center\|max` | 27-point box anchor (for `stock-box-point` / `model-box-point`). |
| `--feature <spec>` | `edge-start:N`, `edge-mid:N`, `edge-end:N`, `circle-center:N`, `hole-top:N`, `hole-bottom:N` | Selected CAD feature origin (for `selected-feature`). |
| `--fixture <sel>` + `--pin <sel>` | Fixture plate ID/name/index + pin ID/name/index | Anchors WCS XY directly to a fixture-plate locating dowel pin (`--origin fixture-pin`). |
| `--z-datum <plane>` | `stock-top`, `plate-top`, `pin-top`, `stock-bottom` | Z zero plane for `--origin fixture-pin`. |
| `--emit-probe-macro [true\|false]` | bool | Emit opt-in G-code probing macro header for the active reference datum pin. |
| `--align <mode>` | `model`, `selected-face-edge`, `select-z-x`, `select-xy-plane` | WCS axis alignment mode. |
| `--z-face <id>`, `--z-edge <id>`, `--x-face <id>`, `--x-edge <id>` | B-Rep Face/Edge `u32` IDs | Orientation references for non-`model` align modes. |
| `--offset <x,y,z>` | `mm` or expressions | Additional signed WCS origin offset. |
| `--flip-z [true\|false]`, `--flip-x [true\|false]` | bool | Flip WCS Z or X axis 180°. |
| `--clock-90 <0..3>` | `0`, `1`, `2`, `3` | Quarter-turn Z-axis clocking steps. |
| `--clock-deg <deg>` | `f64` | Arbitrary Z-axis rotation clocking (`extra_z_rot_deg`). |
| `--slot <wcs>` | `default`, `g54`..`g59`, `g59.1`..`g59.3` | Work offset code emitted in G-code. |

---

## 5. `setup set-rotary`

Configures 4th-axis rotary kinematics on a Setup (`X`/A-axis, `Y`/B-axis, or `Z`/C-axis).

```bash
chipcutter setup set-rotary <project> [--setup <sel>] [OPTIONS]
```

| Flag | Values / Syntax | Description |
|---|---|---|
| `--mode <mode>` | `disabled`, `2-linear`, `indexed`, `simultaneous` | Rotary drive mode. |
| `--axis <ax>` | `a`/`x`, `b`/`y`, `c`/`z` | Rotary centerline axis. |
| `--direction <dir>` | `ccw` (`right-hand`) or `cw` (`left-hand`) | Positive angular rotation polarity. |
| `--axis-letter <ch>` | `A`, `B`, `C`, or `auto` | Explicit G-code rotary axis letter override. |
| `--center-offset <a,b>` | `mm` or expressions | Centerline perpendicular offset in Setup WCS. |
| `--chuck-diameter <expr>` | `mm` or expression | Rotary chuck outer diameter. |
| `--chuck-length <expr>` | `mm` or expression | Chuck jaw axial length (for collision keep-out envelope). |
| `--chuck-side <side>` | `negative` (`-`) or `positive` (`+`) | Which stock end holds the rotary chuck. |
| `--clearance-radius <expr>` | `mm` or expression (alias `--clearance-offset`) | Extra radial clearance outside stock outer radius for safe indexing. |
| `--unwind <policy>` | `continuous`, `shortest`, `positive` | Angular unwind policy. |

> **Rotary Box-Stock Gotcha:** When machining box stock (`FixedBox` / `RelativeBox`) on a 4th-axis setup, remember that stock corners sweep a circumradius `R_corner = hypot(W/2, H/2)` larger than `H/2`. Check `rotary_envelope.stock_outer_radius_mm` and `clearance_radius_mm` in `setup inspect --json`, and ensure operation `Top` / `Clearance` heights clear the sweeping corners!

---

## 6. `setup set-post` & `setup set-target-bodies`

```bash
chipcutter setup set-post <project> [--setup <sel>] --post <profile_id> [-o <out>] [--json]

# Restrict a Setup to specific B-Rep body IDs in a multi-body STEP assembly, or reset with `all`/`clear`
chipcutter setup set-target-bodies <project> [--setup <sel>] --bodies <0,1|all|clear> [-o <out>] [--json]
```
