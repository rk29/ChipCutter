[<- Back to Tutorials Index](README.md)

# Tutorial 27 — Modular Fixture Plates, Dowel-Pin Flips, & Probed-Pin WCS

## Goal

Learn how to machine a two-sided aluminum part from rough bandsaw-cut stock on a **modular fixture plate** (SMW-style `20 mm`, `1/2"`, `1"`, or `10 mm` metric/imperial threaded & reamed grid) without re-finding stock edges after flipping:

1. Pre-bore `N × grid_pitch` registration dowel holes in a vise (**Setup 0 — Vise Dowel-Prep**).
2. Transfer the rough billet onto precision dowel pins and low-profile bolt-down clamps on an **SMW `20 mm` Modular Fixture Plate** (**Setup 1**), machining a **localized facing window** and **tabbed perimeter contour** while avoiding every pin and clamp.
3. Anchor Setup WCS directly to **`Pin 1 @ Plate Top`** (or keep Part/Stock Center WCS with an exact `DX / DY` offset callout) and inspect the GRBL/LinuxCNC setup-sheet datum headers and opt-in probe macro.
4. Flip the part **`180°`** onto the exact same reamed plate holes (**Setup 2**) with volumetric **Tri-Dexel stock carryover** and zero re-zeroing.

![Modular Fixture Plate & Dowel-Pin Flip — Setup 1 on SMW 20mm Plate](../images/samples/fixture-plate-dowel-flip/hero.png)

---

## Quick Launch (Built-In Sample)

To inspect the finished 3-setup project immediately:

```bash
chip-gui --sample fixture-plate-dowel-flip
```

Or build the workflow from scratch starting from the built-in blank mounting plate (`chip-gui --sample sample-plate`) or [`assets/02-contour-plate.step`](assets/02-contour-plate.step).

---

## Part 1 — Understanding Modular Fixture Plate Grids & Hardware Snapping

Modular fixture plates (such as Saunders Machine Works / SMW tooling plates) provide precision-spaced **threaded bolt holes** (for low-profile mod-vise / bolt-down clamps) and **locating dowel holes** (for hardened locating pins). On the **`SMW Metric 20mm`** (`smw-20mm`) plate, the default **`Staggered Combined`** pattern offsets odd rows by `+½ pitch` in both X and Y (`10 mm` half-pitch stagger) so **every slot accepts both `M6` clamp bolts and `Ø6 mm` threaded locating pin adapters**; the imperial and micro presets default to **`Alternating Checkerboard`**:

| Built-In Preset | Grid Pitch | Threaded Hole | Reamed / Locating Dowel Hole | Default Pattern |
|---|---|---|---|---|
| `SMW Metric 20mm` (`smw-20mm`) | `20.0 mm` | `M6` (`6.0 mm`) | `Ø6.0 mm` | **Staggered Combined** (`+½ pitch` X & Y) |
| `SMW Imperial 1/2"` (`smw-half-inch`) | `12.7 mm` (`0.500 in`) | `1/4-20` (`6.35 mm`) | `1/4"` (`6.35 mm`) | Alternating Checkerboard |
| `SMW Imperial 1"` (`smw-1in`) | `25.4 mm` (`1.000 in`) | `3/8-16` (`9.525 mm`) | `3/8"` (`9.525 mm`) | Alternating Checkerboard |
| `SMW Micro 10mm` (`smw-10mm`) | `10.0 mm` | `M4` (`4.0 mm`) | `Ø4.0 mm` | Alternating Checkerboard |

- On **`Staggered Combined`** (`StaggeredCombined`, default for `SMW Metric 20mm`), every grid slot accepts both `M6` clamp bolts and `Ø6 mm` locating pin adapters, giving dense staggered clearance around compact workpieces. *(Legacy `.chip.toml` files that explicitly serialize `hole_pattern` preserve their saved pattern verbatim.)*
- On **`Alternating Checkerboard`** (default for `SMW Imperial 1/2"`, `SMW Imperial 1"`, and `SMW Micro 10mm`), **even `(col + row)`** coordinates are **Threaded Bolt Holes** (clamps) and **odd `(col + row)`** coordinates are **Reamed Dowel Holes** (pins).

ChipCutter validates every pin and clamp coordinate against the active pattern automatically—attempting to put a dowel pin in a threaded-only hole or a clamp bolt in a reamed-only hole on checkerboard grids raises a slot validation error unless **Snap to Nearest Valid Hole** (`--snap`) is enabled.

### Manual Authoring in the Fixtures Tab (Optional)

1. Select **`Setup 1`** in the left **CAM Browser** and open **`Setup Inspector → [Fixtures]`**.
2. Click **`+ Modular Fixture Plate`** and choose **`SMW Metric 20mm`** (defaults to **`Staggered Combined`**).
3. Click **`+ Add Dowel Pin`** (snaps to an open valid locating slot and marks **`Pin 1`** as the **Reference Datum Pin**) and **`+ Add Bolt-Down Clamp`** (snaps to an open threaded slot outside the part).
4. In the 3D viewport, enable **Fixtures** to inspect the translucent plate slab, color-coded grid holes, steel dowel pins, low-profile clamps, and the gold **Probed Datum Pin** crosshair gizmo.

![Setup 1 Fixtures Tab — SMW Metric 20mm Staggered Combined Plate & Opposing Clamps](../images/tutorials/27-modular-fixture-plates-dowel-flip/01-smw-staggered-plate-fixtures.png)

---

## Part 2 — Running the Vise-to-Fixture-Plate Dowel Flip Wizard

Starting from rough stock with **`1.5 mm`** top allowance and **`2.0 mm`** bottom allowance:

1. Open **`Setup → Workholding Wizards → Vise-to-Fixture-Plate Dowel Flip…`** (or press `Ctrl+K` and search `Fixture Plate`).
2. Configure the wizard parameters:

| Parameter | Recommended Value | Why |
|---|---|---|
| **Plate Preset** | `SMW Metric 20mm` | `20.0 mm` pitch, **`Staggered Combined`** (`+½ pitch` X & Y), `Ø6.0 mm` locating pin adapters & `M6` clamp bolts |
| **Flip Axis** | `X Axis (Front-to-Back)` | Mirrors `(col, row) -> (col, -row)`, keeping every pin on the exact same physical locating hole |
| **Pin Count** | `2 Pins (On Axis)` | Compact footprint with exact `N × 20 mm` spacing along X |
| **Pin Diameter / Protrusion / Bore Depth** | `6.0 mm` / `6.0 mm` / `8.0 mm` | `2.0 mm` blind bore clearance prevents the stock from bottoming on pin tips |
| **Low-Profile Clamps** | `2 Clamps` | Auto-placed on clear **opposite-end or opposite-side** slots outside the part & tool radius (enforcing opposing inward clamp directions `u_0 · u_1 < -0.5` for balanced holding!) |
| **Include Setup 0 (Vise Dowel-Prep)** | `Checked` | Pre-bores the `N × 20 mm` dowel holes in rough stock before moving to the plate |
| **Anchor WCS to Reference Pin 1** | `Checked` (`Plate Top`) | Sets `X0 Y0` at probed `Pin 1` and `Z0` on the fixture plate top surface for both Setup 1 and Setup 2 |
| **Localized Facing Window** | `Checked` | Surfaces the part top cleanly inside a keep-out-safe window clear of pins & clamps |
| **Perimeter Tabs** | `Checked` | Holds the freed part cleanly inside the outer stock frame until Setup 2 hat removal |
| **Emit Opt-In Probe Macro** | `Checked` | Appends a commented controller-specific probing checklist (`G38.2` / `G10 L20`) in the G-code header |

3. Review the live preview metrics (**Pin Spacing = `N × 20.00 mm`**, **Flip Alignment Residual = `0.00e0 mm`**, **Min Pin Clearance > 0**) and click **`Apply 3-Setup Workflow`**.

ChipCutter atomically creates all three setups (reversible with a single **`Ctrl+Z`**):
- **`Setup 0 — Vise Dowel-Prep (G54)`**: Machinist vise + parallels gripping rough stock, boring the two `Ø6.02 mm` dowel holes.
- **`Setup 1 — Fixture Plate Op 1 (G54)`**: SMW `20 mm` plate, 2 dowel pins, 2 bolt-down clamps, shared fixture keep-out region, localized facing pass, and tabbed perimeter contour.
- **`Setup 2 — 180° Flipped Plate Op 2 (G55)`**: `180°` flipped WCS anchored to `Pin 1 @ Plate Top`, `FromPrecedingSetup` Tri-Dexel stock carryover from Setup 1, and bottom hat-stock facing.

![Setup 2 — 180° Flipped Plate Op 2 with Tri-Dexel Carryover & Probed Pin WCS](../images/tutorials/27-modular-fixture-plates-dowel-flip/02-probed-pin-wcs-setup2-carryover.png)

---

## Part 3 — Probed Dowel-Pin WCS vs. Part-Center WCS Offset Callouts

Open **`Setup Inspector → [WCS & Post]`** on **`Setup 1`**:

- **Option A — Anchor WCS Directly to Probed Pin (`Fixture Datum Pin`, Default in Wizard):**
  - `Origin Mode = Fixture Datum Pin`, `Pin = Pin 1`, `Z Datum = Plate Top` (or `Stock Top`).
  - `Pin 1` sits at exact **`(0.000, 0.000)`** in Setup WCS; part and toolpath coordinates shift automatically by `(-pin_x, -pin_y)`.
  - On the machine: probe the center of `Pin 1` to set `G54 X0 Y0`, touch off the fixture plate top to set `Z0`, run Setup 1, flip the part `180°` onto the exact same pins, and run Setup 2 **with zero re-probing**!
- **Option B — Keep Stock/Part Center WCS with Reference Pin Offset Callout:**
  - Leave `Origin Mode = Stock Box Point (Top Center)` while keeping `is_reference_datum = true` on `Pin 1`.
  - Setup Inspector displays the exact **`WCS Origin from Pin: DX / DY`** vector so you can probe `Pin 1` and type `G10 L20 P1 X<pin_x> Y<pin_y>` (also printed in the posted G-code header!).

### Inspecting Posted G-Code Headers

Press **`Ctrl+G`** to generate all setups, run **3D Simulation** (`Tri-Dexel`, verify `0 Crashes` and `0 Fixture Collisions`), and open **`[G-Code Preview]`**:

```gcode
( Datum Pin:    Pin 1 grid [-4,1] dia 6mm                    )
( WCS Zero:     At Datum Pin | Z0: Plate Top                 )
( Part Center from Pin: X80.000 Y-20.000 mm                  )
( --- PROBE DATUM SETUP [GRBL/grblHAL] ---                   )
( 1. Probe center of Datum Pin 'Pin 1' [dia 6mm]             )
( 2. Set WCS XY zero: G10 L20 P1 X0 Y0                       )
( 3. Touch off Z0 at Plate Top: G10 L20 P1 Z0                )
```

Every GRBL header line stays strictly within the **`<= 80` character** controller line limit, and the opt-in probe macro block is emitted only when **`Emit Probe Datum Macro`** is enabled.

![G-Code Preview — Datum Pin Setup Header & Opt-In GRBL Probe Macro](../images/tutorials/27-modular-fixture-plates-dowel-flip/03-fixture-plate-gcode-probe-header.png)

---

## Part 4 — Headless CLI Workflow (`chipcutter`)

Every step in this guide can also be automated headlessly from the terminal:

```bash
# 1. Create a blank project from the sample mounting plate with top & bottom stock allowances
chipcutter generate-sample-step /tmp/plate.step --project-out /tmp/plate.chip.toml --empty-project
chipcutter setup set-stock /tmp/plate.chip.toml --top-offset 1.5 --bottom-offset 2.0

# 2. Option A: Compose a modular fixture plate manually (plate + pins + clamps + probed-pin WCS)
chipcutter workholding add-plate /tmp/plate.chip.toml --preset smw-20mm --json
chipcutter workholding add-pin /tmp/plate.chip.toml --fixture plate_1 --grid -3,0 --reference-datum --json
chipcutter workholding add-plate-clamp /tmp/plate.chip.toml --fixture plate_1 --grid -4,-2 --yaw 180 --json
chipcutter setup set-wcs /tmp/plate.chip.toml --origin fixture-pin --fixture plate_1 --pin pin_1 \
    --z-datum plate-top --emit-probe-macro true --json
chipcutter setup inspect /tmp/plate.chip.toml --json

# 3. Option B: Run the full 3-setup Vise-to-Fixture-Plate Dowel Flip Wizard in one command
chipcutter generate-sample-step /tmp/plate2.step --project-out /tmp/flip.chip.toml --empty-project
chipcutter setup set-stock /tmp/flip.chip.toml --top-offset 1.5 --bottom-offset 2.0
chipcutter workholding plate-flip-wizard /tmp/flip.chip.toml \
    --preset smw-20mm --flip-axis x --pin-count 2 --clamp-count 2 \
    --include-vise-prep true --probed-pin-wcs true --z-datum plate-top \
    --localized-facing true --perimeter-tabs true --emit-probe-macro true --json

# 4. Validate, simulate all 3 setups with Tri-Dexel carryover, and build verified G-code
chipcutter validate /tmp/flip.chip.toml --json
chipcutter simulate /tmp/flip.chip.toml --all-setups --engine tri-dexel --json
chipcutter build /tmp/flip.chip.toml -o /tmp/flip_grbl --post grbl
chipcutter build /tmp/flip.chip.toml -o /tmp/flip_linuxcnc --post linuxcnc
```
