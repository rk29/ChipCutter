# Workholding Fixtures, Wizards, & Shared Keep-Out Regions

Covers all 13 `chipcutter workholding` subcommands (`list`, `add-vise`, `add-clamp`, `add-spoilboard`, `add-plate`, `add-pin`, `add-plate-clamp`, `add-rotary`, `add-model`, `remove`, `flip-jig`, `plate-flip-wizard`, `soft-jaws`) and all 7 `chipcutter keepout` subcommands (`list`, `add`, `edit`, `remove`, `link`, `unlink`, `apply-to-setup`).

Every fixture added to a Setup is resolved into a 3D WCS solid mesh and checked against cutting, linking, rapid, and holder sweeps during `simulate` and `build` (Rule 6: Fixture Collision).

---

## 1. Inspecting & Removing Fixtures

```bash
chipcutter workholding list <project_or_chipz> [--setup <sel>] [--json]
chipcutter workholding remove <project> --id <fixture_id|name|index> [--setup <sel>] [-o <out>] [--json]
```

---

## 2. Parametric Workholding Fixtures

### `workholding add-vise`
Adds a two-jaw machinist vise (with optional step shelves and parallels) clamped around the Setup's stock.

```bash
chipcutter workholding add-vise <project> [--setup <sel>] [OPTIONS]
```

| Flag | Default | Description |
|---|---|---|
| `--axis <y\|x>` | `y` | Clamping axis (`y` = front/rear jaws, `x` = left/right jaws). |
| `--jaw-width`, `--jaw-thickness`, `--jaw-height <mm>` | `100`, `18`, `38` | Jaw plate dimensions. |
| `--grip-depth <mm>` | `5.0` | Height of stock bottom gripped inside jaws. |
| `--step-depth`, `--step-height <mm>` | `0.0`, `0.0` | Optional inward step-shelf dimensions (`0` = flat jaws). |
| `--parallels` / `--parallel-thickness <mm>` | `false` / `3.175` | Include machinist parallels beneath the stock. |
| `--fixed-side <positive\|negative>` | `positive` | Stationary jaw side (`positive` = rear/+Y or right/+X). |
| `--clearance <mm>` | `1.0` | Safety clearance margin halo. |
| `--name <str>`, `-o <out>`, `--json` | — | Optional display name, output file, JSON report. |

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

### `workholding add-pin` & `workholding add-plate-clamp`
Attach grid-snapped locating dowel pins and low-profile bolt-down clamps to an existing `FixturePlate`:

```bash
chipcutter workholding add-pin <project> \
  --fixture <plate_id|name|idx> --grid <col,row> \
  [--diameter <mm>] [--protrusion <mm>] [--reference-datum] [--snap] \
  [--name <str>] [--setup <sel>] [-o <out>] [--json]

chipcutter workholding add-plate-clamp <project> \
  --fixture <plate_id|name|idx> --grid <col,row> \
  [--yaw <deg>] [--z-ref stock-top|stock-bottom|wcs-origin] [--z-offset <mm>] \
  [--strap <LxWxH>] [--nose <mm>] [--snap] \
  [--name <str>] [--setup <sel>] [-o <out>] [--json]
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
  [--bolt-pattern none|kurt6|milo4|carvera] [--z-band-bottom 0] \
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
```
