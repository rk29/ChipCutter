# Workholding Fixtures, Wizards, & Shared Keep-Out Regions

Covers all 22 `chipcutter workholding` subcommands (`list`, `add-vise`, `add-vblock`, `add-parallels`, `add-block-123`, `add-clamp`, `add-spoilboard`, `add-plate`, `add-pin`, `edit-pin`, `add-plate-clamp`, `edit-plate-clamp`, `add-rotary`, `add-model`, `edit`, `duplicate`, `reorder`, `set-auto-avoid`, `remove`, `flip-jig`, `plate-flip-wizard`, `soft-jaws`) and all 10 `chipcutter keepout` subcommands (`list`, `add`, `edit`, `remove`, `link`, `unlink`, `apply-to-setup`, `promote`, `detach`, `reorder`).

Every fixture added to a Setup is resolved into a 3D WCS solid mesh and checked against cutting, linking, rapid, and holder sweeps during `simulate` and `build` (Rule 6: Fixture Collision).

---

## 1. Inspecting, Editing, Reordering, & Removing Fixtures

```bash
chipcutter workholding list <project_or_chipz> [--setup <sel>] [--json]

chipcutter workholding edit <project> --id <fixture_id|name|index> \
  [--name <str>] [--enabled true|false] [--clearance <mm>] [--allowed-overcut <mm>] \
  [--offset <x,y[,z]>] [--rotate <rx,ry,rz>] [--yaw <deg>] [--z-ref <ref>] [--z-offset <mm>] \
  [--kind-json <json|@file.json>] [--setup <sel>] [-o <out>] [--json]

chipcutter workholding duplicate <project> --id <fixture_id|name|index> [--setup <sel>] [-o <out>] [--json]
chipcutter workholding reorder <project> --id <fixture_id|name|index> --to <0_based_idx> [--setup <sel>] [-o <out>] [--json]
chipcutter workholding set-auto-avoid <project> --enabled true|false [--setup <sel>] [-o <out>] [--json]

# Remove an entire fixture OR a single dowel pin / plate clamp from a FixturePlate
chipcutter workholding remove <project> --id <fixture_id|name|index> \
  [--hardware-id <pin_or_clamp_id>] [--setup <sel>] [-o <out>] [--json]
```

> `--hardware-id` accepts aliases `--pin-id` and `--clamp-id`. When removing a dowel pin that was referenced as a Setup's `FixtureDatumPin` WCS origin, the WCS origin is reset automatically.

---

## 2. Parametric Workholding Fixtures

### `workholding add-vise`
Adds a two-jaw machinist vise (`generic` 100 mm or `inception-low-profile` 75 mm / 128 mm capacity, with optional reversible `3 mm` step jaws, vise base body, and parallels) clamped around the Setup's stock.

```bash
chipcutter workholding add-vise <project> [--setup <sel>] [OPTIONS]
```

| Flag | Default | Description |
|---|---|---|
| `--preset <generic\|inception-low-profile>` | `generic` | Catalog vise preset (`inception-low-profile` sets 75×14×20 mm jaws, 210×35 mm body, 128 mm max opening). |
| `--jaw-mode <serrated\|step-smooth-3mm>` | `serrated` | Reversible jaw face mode for `inception-low-profile` (`step-smooth-3mm` activates the 3 mm step shelf). |
| `--include-body [true\|false]` / `--no-body` | preset default | Include or omit watertight vise base body beneath jaws (`true` for `inception-low-profile`, `false` for `generic`). |
| `--axis <y\|x>` | `y` | Clamping axis (`y` = front/rear jaws, `x` = left/right jaws). |
| `--jaw-width`, `--jaw-thickness`, `--jaw-height <mm>` | preset default | Optional jaw plate dimension overrides (`100/18/38` generic, `75/14/20` inception-low-profile). |
| `--grip-depth <mm>` | preset default | Height of stock bottom gripped inside jaws (`5.0` generic, `6.0` serrated / `3.0` step-smooth-3mm). |
| `--step-depth`, `--step-height <mm>` | preset default | Optional inward step-shelf dimension overrides (`3.0` for `step-smooth-3mm`, else `0.0`). |
| `--parallels` / `--parallel-thickness <mm>` | `false` / `3.175` | Include machinist parallels beneath the stock. |
| `--fixed-side <positive\|negative>` | `positive` | Stationary jaw side (`positive` = rear/+Y or right/+X). |
| `--clearance <mm>` | `1.0` | Safety clearance margin halo. |
| `--name <str>`, `-o <out>`, `--json` | — | Optional display name, output file, JSON report. |

### `workholding add-vblock`
Adds a parametric precision V-block cradle with analytic tangent seating for round or 45° square-diamond bar stock and an optional overhead yoke/bridge strap clamp.

```bash
chipcutter workholding add-vblock <project> [--setup <sel>] [OPTIONS]
```

| Flag | Default | Description |
|---|---|---|
| `--axis <x\|y>` | `x` | Setup WCS axis along which the V-groove channel runs. |
| `--v-angle <deg>` | `90.0` | Included V-groove angle (`[30, 150]` deg). |
| `--width`, `--length`, `--height <mm>` | `50`, `60`, `40` | Overall V-block width, length along groove, and shoulder height. |
| `--groove-depth <mm>` | `18.0` | Vertical V-groove depth downward from top shoulders. |
| `--pair-count <1\|2>` / `--pair-spacing <mm>` | `1` / `0.0` | Single block or matched pair (`0` = auto-span stock ends). |
| `--stock-profile <round\|square-diamond>` | `round` | Seated bar cross-section profile. |
| `--seat-mode <auto\|explicit-z>` | `auto` | Auto-seat tangent in V-cradle or place top shoulders at `--z-ref` + `--z-offset`. |
| `--bridge-clamp [true\|false]` / `--no-bridge-clamp` | `false` | Include overhead bridge strap clamp with vertical screw tower. |
| `--offset-x`, `--offset-y`, `--z-offset <mm>` | `0.0` | Center XY offsets and vertical Z offset (`--z-ref stock_bottom`). |
| `--clearance <mm>`, `--name`, `-o`, `--json` | `1.0` | Safety clearance margin halo, display name, output path, JSON report. |

### `workholding add-parallels`
Adds a matched pair of machinist parallels elevating raw stock beneath its outer clamping edges with an open central through-cut channel.

```bash
chipcutter workholding add-parallels <project> [--setup <sel>] [OPTIONS]
```

| Flag | Default | Description |
|---|---|---|
| `--preset <id>` | `thin-3mm` | `thin-eighth` (1/8"×1"×6"), `thin-3mm` (3×24×150 mm), `heavy-quarter` (1/4"×1"×6"), `heavy-6mm` (6×24×150 mm), `custom`. |
| `--axis <y\|x>` | `y` | Clamping axis across which the twin bars are spaced (`y` = bars run along X). |
| `--width`, `--height`, `--length <mm>` | preset default | Optional bar thickness, elevation height, and length overrides. |
| `--auto-space [true\|false]` / `--spacing <mm>` | `true` / — | Auto-align outer faces flush to stock edges, or set explicit outer-to-outer span. |
| `--z-ref <ref>` / `--z-offset <mm>` | `stock_bottom` / `0.0` | Top supporting face Z datum (`stock_bottom`, `stock_top`, `wcs_origin`) and signed offset. |
| `--clearance <mm>`, `--name`, `-o`, `--json` | `1.0` | Safety clearance margin halo, display name, output path, JSON report. |

### `workholding add-block-123`
Adds precision imperial (`1" × 2" × 3"` = `25.4 × 50.8 × 76.2 mm`) or metric (`25 × 50 × 75 mm`) 1-2-3 setup blocks in any of the three orthogonal face-up orientations.

```bash
chipcutter workholding add-block-123 <project> [--setup <sel>] [OPTIONS]
```

| Flag | Default | Description |
|---|---|---|
| `--standard <imperial\|metric>` | `imperial` | Imperial 1-2-3 (`25.4×50.8×76.2 mm`) or Metric 25-50-75 (`25×50×75 mm`). |
| `--orientation <1-up\|2-up\|3-up>` | `1-up` | Face-up vertical height: `1-up` (1"/25 mm), `2-up` (2"/50 mm), or `3-up` (3"/75 mm). |
| `--layout <single\|riser-pair\|end-stop>` | `single` | Single individual setup block (default), twin matched risers under stock, or vertical end stop. |
| `--x`, `--y <mm>` / `--pair-spacing <mm>` | `0.0` / `80.0` | Anchor XY offset and twin riser center-to-center spacing. |
| `--yaw <deg>` / `--z-ref <ref>` / `--z-offset <mm>` | `0.0` / `stock_bottom` / `0.0` | XY yaw rotation and vertical Z datum (`stock_bottom`, `stock_top`, `wcs_origin`). |
| `--clearance <mm>`, `--name`, `-o`, `--json` | `1.0` | Safety clearance margin halo, display name, output path, JSON report. |

### `workholding add-clamp`
Adds a parametric toe/strap clamp (with heel riser and T-slot stud tower).

```bash
chipcutter workholding add-clamp <project> --x <mm> --y <mm> [OPTIONS]
```

| Flag | Default | Description |
|---|---|---|
| `--x <mm>`, `--y <mm>` | required | Clamp nose contact XY in Setup WCS. |
| `--yaw <deg>` | `0.0` | Outward approach yaw (`0` = extends toward `+X`). |
| `--z-ref <ref>` | `stock_top` | `stock_top`, `stock_bottom`, or `wcs_origin`. |
| `--z-offset <mm>` | `0.0` | Signed Z offset from `--z-ref`. |
| `--strap-length`, `--strap-width`, `--strap-height <mm>` | `45`, `16`, `10` | Strap dimensions. |
| `--nose-overhang <mm>` | `6.0` | Nose overlap onto stock edge. |
| `--stud-diameter`, `--stud-height <mm>` | `8.0`, `12.0` | T-slot stud/bolt geometry protruding above strap. |
| `--clearance <mm>` | `1.0` | Safety clearance margin halo. |

### `workholding add-spoilboard`
Adds a sacrificial MDF or tooling-plate spoilboard beneath the stock with configurable permitted through-cut overcut.

```bash
chipcutter workholding add-spoilboard <project> [--setup <sel>] [OPTIONS]
```

Flags & defaults: `--z-ref stock_bottom` (`stock_top`/`wcs_origin`), `--z-offset 0.0`, `--thickness 18.0`, `--margin-xy 25.0`, `--allowed-overcut 0.5`, `--clearance 0.5`, `--name`, `-o`, `--json`.

---

## 3. Modular Fixture Plates (`add-plate`, `add-pin`, `add-plate-clamp`)

### `workholding add-plate`
Adds an SMW-style or custom modular threaded/dowel fixture plate.

```bash
chipcutter workholding add-plate <project> [--preset <preset>] [OPTIONS]
```

| Flag | Default / Values | Description |
|---|---|---|
| `--preset <id>` | `smw-20mm` | `smw-20mm`, `smw-carvera-air-20mm`, `smw-half-inch`, `smw-1in`, `smw-10mm`, `custom`. |
| `--pattern <pat>` | preset default | `checkerboard`, `combined`, `rows`, `staggered-combined`, `staggered-rows`. |
| `--pitch <mm>` | preset default | Grid hole pitch override. |
| `--size <WxD>` | preset default | Slab XY size (`WxD` or `W,D` in `mm`). |
| `--thickness <mm>` | preset default | Slab thickness override. |
| `--origin-xy <X,Y>` | `0,0` | Plate grid `(0, 0)` origin offset in Setup WCS. |
| `--z-ref <ref>` | `stock-bottom` | `stock-bottom`, `stock-top`, `wcs-origin` (+ `--z-offset <mm>`). |
| `--clearance <mm>` | `1.0` | Safety clearance margin halo. |

### `workholding add-pin`, `edit-pin`, `add-plate-clamp`, & `edit-plate-clamp`
Attach or update grid-snapped locating dowel pins and low-profile bolt-down clamps on an existing `FixturePlate`:

```bash
chipcutter workholding add-pin <project> \
  --fixture <plate_id|name|idx> --grid <col,row> \
  [--diameter <mm>] [--protrusion <mm>] [--reference-datum] [--snap] \
  [--name <str>] [--setup <sel>] [-o <out>] [--json]

chipcutter workholding edit-pin <project> \
  --fixture <plate_id|name|idx> --pin <pin_id|name|idx> \
  [--grid <col,row>] [--diameter <mm>] [--protrusion <mm>] \
  [--name <str>] [--reference-datum true|false] [--snap] \
  [--setup <sel>] [-o <out>] [--json]

chipcutter workholding add-plate-clamp <project> \
  --fixture <plate_id|name|idx> --grid <col,row> \
  [--yaw <deg>] [--z-ref stock-top|stock-bottom|wcs-origin] [--z-offset <mm>] \
  [--strap <LxWxH>] [--nose <mm>] [--snap] \
  [--name <str>] [--setup <sel>] [-o <out>] [--json]

chipcutter workholding edit-plate-clamp <project> \
  --fixture <plate_id|name|idx> --clamp <clamp_id|name|idx> \
  [--grid <col,row>] [--yaw <deg>] [--z-ref stock-top|stock-bottom|wcs-origin] [--z-offset <mm>] \
  [--strap <LxWxH>] [--nose <mm>] [--name <str>] [--snap] \
  [--setup <sel>] [-o <out>] [--json]
```

> Use `--reference-datum` on Pin 1, then pair with `setup set-wcs --origin fixture-pin --fixture <plate> --pin <pin> --z-datum stock-top` (see [setups-wcs-stock.md](setups-wcs-stock.md#4-setup-set-wcs)) to zero the job directly off a probed precision dowel!

---

## 4. 4th-Axis Rotary & Imported 3D Fixture Models

### `workholding add-rotary`
Adds a built-in 4th-axis rotary module fixture (headstock, 3-jaw/4-jaw chuck, optional live-center tailstock & mounting base plate).

```bash
chipcutter workholding add-rotary <project> [--setup <sel>] [OPTIONS]
```

| Flag | Default / Values | Description |
|---|---|---|
| `--preset <id>` | `carvera-air` | `carvera-air`, `makera-z1` (aliases `carvera-z1`/`z1`), `custom`. |
| `--chuck <kind>` | preset default | `3-jaw` or `4-jaw`. |
| `--jaws <dir>` | preset default | `forward` or `reverse` stepped jaw orientation. |
| `--axis <x\|y\|z>` | Setup rotary axis (else `x`) | Rotary centerline axis. |
| `--chuck-end <negative\|positive>` | Setup rotary side | End of stock gripped by chuck. |
| `--tailstock` / `--no-tailstock` | preset default | Include or omit opposite-end live-center tailstock. |
| `--base-plate` / `--no-base-plate` | preset default | Include or omit mounting base plate. |
| `--clearance <mm>` | `1.0` | Safety clearance margin halo. |

### `workholding add-model`
Imports any custom 3D fixture model (`.step`/`.stp`/`.stl`/`.obj`/`.3mf`) with `role = fixture` and attaches it to a Setup.

```bash
chipcutter workholding add-model <project> <fixture_model_path> \
  [--setup <sel>] [--name <str>] [--model-id <id>] [--mesh-units auto|mm|in|...] \
  [--offset <x,y,z>] [--rotate <rx,ry,rz>] [--clearance 1.0] [-o <out>] [--json]
```

---

## 5. Multi-Setup Workholding Wizards

### `workholding flip-jig`
Generates symmetric two-sided dowel-pin registration holes, Op-1 dowel drilling, optional spoilboard pin setup, and a paired 180°-flipped Op-2 setup with volumetric stock carryover.

```bash
chipcutter workholding flip-jig <project> [--setup <sel>] \
  [--axis x|y] [--pin-dia 6.0] [--pin-clearance 0.02] [--count 2|4] \
  [--poka-yoke 0.0] [--edge-margin 6.0] [--stock-depth 0.0] \
  [--spoilboard-depth 10.0] [--pin-protrusion 6.0] [--no-spoilboard] \
  [-o <out>] [--json]
```

### `workholding plate-flip-wizard`
End-to-end Vise-to-Fixture-Plate Dowel Flip Wizard: optional Setup 0 vise dowel-prep, Setup 1 modular plate + grid pins/clamps + probed-pin WCS + localized facing/tabs, and 180°-flipped Setup 2 with stock carryover.

```bash
chipcutter workholding plate-flip-wizard <project> [--setup <sel>] \
  [--preset smw-20mm|smw-carvera-air-20mm|smw-half-inch|smw-1in|smw-10mm|custom] \
  [--pitch <mm>] [--size <WxD>] [--thickness <mm>] [--pattern <pat>] \
  [--flip-axis x|y] [--pin-count 2|4] [--pin-dia <mm>] [--pin-protrusion <mm>] [--pin-depth <mm>] \
  [--clamp-count 0|2|4] [--include-vise-prep [true|false]] [--probed-pin-wcs [true|false]] \
  [--z-datum stock-top|plate-top|pin-top|stock-bottom] \
  [--localized-facing [true|false]] [--perimeter-tabs [true|false]] \
  [--emit-probe-macro [true|false]] [-o <out>] [--json]
```

### `workholding soft-jaws`
Generates a CNC-machinable contoured soft-jaw Setup (`--add-setup`) and/or watertight 3D-printable `fixed_jaw.stl` + `movable_jaw.stl` (`--export-stl-dir`).

```bash
chipcutter workholding soft-jaws <project> [--setup <sel>] \
  [--axis y|x] [--jaw-width 100] [--jaw-depth 25] [--jaw-height 38] \
  [--jaw-gap 6] [--grip-depth 4] [--clearance 0.05] [--corner-relief 1.5] \
  [--bolt-pattern none|kurt6|milo4|carvera|inception-low-profile] [--z-band-bottom 0] \
  [--add-setup] [--export-stl-dir <dir>] [-o <out>] [--json]
```

---

## 6. Shared Avoid / Keep-Out Regions (`chipcutter keepout`)

Reusable keep-out regions prevent toolpaths from cutting into clamps, pins, fixtures, or protected CAD/sketch areas across multiple operations.

```bash
chipcutter keepout list <project_or_chipz> [--json]

chipcutter keepout add <project> \
  [--name <str>] [--id <id>] \
  [--sketches <specs>] [--faces <ids>] [--edges <ids>] [--holes <ids>] \
  [--fixtures <fixture_ids>] [--box <cx,cy,cz,sx,sy,sz>] [--setup <sel>] [--yaw <deg>] \
  [--radial-clearance <expr>] [--axial-clearance <expr>] [--suppressed] \
  [-o <out>] [--json]

chipcutter keepout edit <project> --id <id|name|idx> \
  [--name <str>] [--radial-clearance <expr|none>] [--axial-clearance <expr|none>] \
  [--suppressed true|false] [--sketches ...] [--faces ...] [--edges ...] [--holes ...] \
  [--fixtures ...] [--clear-geometry] [-o <out>] [--json]

chipcutter keepout remove <project> --id <id|name|idx> [-o <out>] [--json]
chipcutter keepout link <project> --id <id|name|idx> --op <op_sel> [--setup <sel>] [-o <out>] [--json]
chipcutter keepout unlink <project> --id <id|name|idx> --op <op_sel> [--setup <sel>] [-o <out>] [--json]

# Apply a shared keep-out and/or enable `avoid_all_fixtures` across every op in a Setup
chipcutter keepout apply-to-setup <project> [--setup <sel>] \
  [--id <keepout_id>] [--unlink] [--avoid-all-fixtures true|false] [-o <out>] [--json]

# Promote an operation's local keep-out into a reusable shared region, detach back to local, or reorder
chipcutter keepout promote <project> --op <op_sel> [--setup <sel>] [--name <str>] [-o <out>] [--json]
chipcutter keepout detach <project> --id <id|name|idx> --op <op_sel> [--setup <sel>] [-o <out>] [--json]
chipcutter keepout reorder <project> --id <id|name|idx> --to <0_based_idx> [-o <out>] [--json]
```
