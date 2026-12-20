[<- Back to Sample Projects Gallery](README.md)

# Radial Clamp Lugs (6× Polar Array)

**Category:** 3D STEP Solids · **Material:** Aluminum 6061-T6 (`aluminum-6061-t6`) · **Setups:** 1 (`G54`) · **Operations:** 3

```bash
chip-gui --sample polar-radial-array
```

![Radial Clamp Lugs — 6x Polar Array & Bolt Circle](../images/samples/polar-radial-array/hero.png)

## Overview & What It Demonstrates

This circular-pattern showcase instantiates a single tapered `30 × 24 × 10 mm` radial clamp lug (`radial_clamp_lug.step`) six times around `(0, 0)` using `PartPatternSpec::Polar2D` (`count = 6`, `radius = 41.0 mm`, `sweep = 360°`, `rotate_instances = true`), producing a symmetric `60°`-indexed radial ring inside a compact `128 × 119 × 11 mm` 6061-T6 plate:

| # | Operation | Strategy | Cutter & Preset | Highlights |
|---|---|---|---|---|
| 1 | **Face Plate Top (1.0mm)** | `Facing` | `Ø38.0 mm` 3-Insert Face Mill · `Aluminum 6061` | Faces `1.0 mm` top stock across all six radial lugs |
| 2 | **6x Ø6mm Radial Bolt Circle** | `DrillBore` | `Ø6.0 mm` 118° Stub Drill · `Aluminum 6061` | Single part-local hole binding automatically drills the complete `Ø88 mm` 6-hole bolt circle |
| 3 | **6x Radial Lug Contours + Holding Tabs** | `Contour2D` (`PartOuterSilhouettes`) | `Ø6.0 mm` 3FL Flat Endmill · `Aluminum 6061 - Roughing` | Profiles all six rotated radial sector lugs with `18` automatic perimeter holding tabs (`3` per lug) and `0.000 mm` gouge |

### Progressive Operation Captures

![Op 1 — Face Plate Top](../images/samples/polar-radial-array/op_01_face.png)

![Op 2 — 6x Radial Bolt Circle Drilling](../images/samples/polar-radial-array/op_02_bolt_circle.png)

![Op 3 — 6x Radial Lug Contours with Holding Tabs](../images/samples/polar-radial-array/op_03_radial_contours.png)

---

## Headless CLI Equivalent

```bash
chipcutter generate-sample-step /tmp/radial_lug.step --tutorial polar-radial-array --project-out /tmp/polar_lugs.chip.toml
chipcutter validate /tmp/polar_lugs.chip.toml --json
chipcutter simulate /tmp/polar_lugs.chip.toml --json
chipcutter build /tmp/polar_lugs.chip.toml -o /tmp/polar_lugs_gcode --post grbl
```
