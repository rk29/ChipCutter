[<- Back to Sample Projects Gallery](README.md)

# Modular Fixture Plate & Dowel-Pin Flip (`G54`–`G55`)

**Category:** Workholding & Multi-Setup Stock Carryover · **Setups:** 3 (`Setup 0` Vise Dowel-Prep + `Setup 1` Plate Op 1 + `Setup 2` 180° Flipped Plate Op 2) · **Operations:** 4

```bash
chip-gui --sample fixture-plate-dowel-flip
```

![Modular Fixture Plate & Dowel-Pin Flip — Setup 1 on SMW 20mm Plate](../images/samples/fixture-plate-dowel-flip/hero.png)

## Overview & What It Demonstrates

This three-setup modular fixture-plate showcase demonstrates ChipCutter's Phase 29 **SMW-style Modular Fixture Plate**, **Vise-to-Fixture-Plate Dowel Flip Wizard**, and **Probed Dowel-Pin WCS** workflow on a prismatic aluminum mounting plate starting from rough stock:

| Setup | Work Offset | Workholding Fixtures | WCS Origin & Operations |
|---|---|---|---|
| **Setup 0 — Vise Dowel-Prep** | `G54` | Machinist Vise + Parallels | Stock Top Center · 1. Pre-bore 2× `Ø6.02 mm` dowel holes spaced at an exact integer multiple of the SMW `20 mm` plate pitch |
| **Setup 1 — Fixture Plate Op 1** | `G54` | SMW `20 mm` Modular Fixture Plate (`Staggered Combined` grid) + 2× `Ø6 mm` Dowel Pins + 2× Opposing Low-Profile Bolt-Down Clamps | **Probed `Pin 1 @ Plate Top`** (+ opt-in probe macro) · 1. Localized Facing Window (clear of pins & clamps) · 2. Perimeter 2D Contour with Holding Tabs |
| **Setup 2 — 180° Flipped Plate Op 2** | `G55` | SMW `20 mm` Modular Fixture Plate (same flip-invariant locating holes & balanced opposing clamps) | **Probed `Pin 1 @ Plate Top`** + `FromPrecedingSetup` Tri-Dexel Carryover · 1. Face Bottom Hat Stock |

- **Parametric Modular Fixture Plate, `Staggered Combined` Grid, & Balanced Opposing Clamps:** Uses the built-in `SMW Metric 20mm` **`Staggered Combined`** (`+½ pitch` X & Y) default pattern where every slot accepts both `M6` clamp bolts and `Ø6 mm` locating pin adapters (while imperial/micro presets retain `Alternating Checkerboard`, and legacy `.chip.toml` files preserve explicit `hole_pattern` verbatim). Automatic 2-clamp placement enforces **opposite-end or opposite-side** inward clamp directions (`u_0 · u_1 < -0.5`) so clamping forces stay balanced across the billet, and every pin and clamp resolves into watertight 3D collision solids checked by Rule 6 `FixtureCollision` and automatic rapid lifting.
- **Exact `N × grid_pitch` Flip-Invariant Registration:** Setup 0 pre-bores dowel holes in rough stock at an exact integer multiple of `20 mm`, ensuring that flipping the workpiece `180°` around the X axis drops straight back onto the exact same physical reamed dowel holes with `< 1e-9 mm` theoretical alignment residual.
- **Probed Dowel-Pin WCS (`Pin 1 @ Plate Top`) & Setup-Sheet Headers:** Anchoring Setup 1 and Setup 2 directly to `Pin 1` eliminates re-probing stock edges after flipping—probe `Pin 1` once, set `Z = 0` on the fixture plate top surface, and inspect the emitted GRBL-safe (`<= 80` char) `Datum Pin:`, `WCS Zero: At Datum Pin`, `Part Center from Pin:`, and opt-in `PROBE DATUM SETUP` headers.

![Setup 2 — 180° Flipped Plate Op 2 with Tri-Dexel Carryover & Probed Pin WCS](../images/samples/fixture-plate-dowel-flip/setup_02_flipped_plate.png)

Related step-by-step guide: [Tutorial 27 (Modular Fixture Plates, Dowel-Pin Flips, & Probed-Pin WCS)](../tutorials/27-modular-fixture-plates-dowel-flip.md).

---

## Headless CLI Equivalent

```bash
# Seed a rough-stock project and run the Vise-to-Fixture-Plate Dowel Flip Wizard
chipcutter generate-sample-step /tmp/plate.step --project-out /tmp/plate_job.chip.toml --empty-project
chipcutter setup set-stock /tmp/plate_job.chip.toml --top-offset 1.5 --bottom-offset 2.0
chipcutter workholding plate-flip-wizard /tmp/plate_job.chip.toml \
    --preset smw-20mm --flip-axis x --pin-count 2 --clamp-count 2 \
    --include-vise-prep true --probed-pin-wcs true --z-datum plate-top \
    --localized-facing true --perimeter-tabs true --emit-probe-macro true --json

# Validate, simulate all 3 setups with Tri-Dexel carryover, and post GRBL G-code
chipcutter validate /tmp/plate_job.chip.toml --json
chipcutter simulate /tmp/plate_job.chip.toml --all-setups --engine tri-dexel --json
chipcutter build /tmp/plate_job.chip.toml -o /tmp/plate_gcode --post grbl
```
