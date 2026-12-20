[<- Back to Sample Projects Gallery](README.md)

# Multi-Up Batch Plate (3×2 Rectangular Array)

**Category:** 3D STEP Solids · **Material:** Aluminum 6061-T6 (`aluminum-6061-t6`) · **Setups:** 1 (`G54`) · **Operations:** 4

```bash
chip-gui --sample batch-rectangular-array
```

![Multi-Up Batch Plate — 3x2 Rectangular Array & Shared Bridges](../images/samples/batch-rectangular-array/hero.png)

## Overview & What It Demonstrates

This 6-up production batch plate uses `PartPatternSpec::Rectangular2D` (`3 × 2` array, `51.0 × 39.0 mm` pitch) to instantiate six `44 × 32 × 10 mm` R4-filleted clamp plates from a single STEP model (`batch_clamp_plate.step`) with `7.0 mm` inter-part channels linking every adjacent row and column:

| # | Operation | Strategy | Cutter & Preset | Highlights |
|---|---|---|---|---|
| 1 | **Face 6-Up Batch Billet** | `Facing` | `Ø38.0 mm` 3-Insert Face Mill · `Aluminum 6061` | Faces `1.0 mm` top stock across all six parts in a single unified pass sequence |
| 2 | **6x Center Pockets (Batch)** | `Pocket2D` | `Ø6.0 mm` 3FL Flat Endmill · `Aluminum 6061 - Roughing` | Machines all six `18 × 16 × 4.5 mm` central recesses from one part-local face binding |
| 3 | **12x Ø6mm Mounting Holes (Batch)** | `DrillBore` | `Ø6.0 mm` 118° Stub Drill · `Aluminum 6061` | Drills all twelve mounting holes across the `3 × 2` grid |
| 4 | **6x Outer Contours + Shared Bridges** | `Contour2D` (`PartOuterSilhouettes`) | `Ø6.0 mm` 3FL Flat Endmill · `Aluminum 6061 - Roughing` | Profiles all six R4-filleted plates with **`7` cyan shared holding bridges** linking adjacent rows and columns plus outer frame tabs |

### Progressive Operation Captures

![Op 1 — Face 6-Up Batch Billet](../images/samples/batch-rectangular-array/op_01_face.png)

![Op 2 — 6x Center Pockets](../images/samples/batch-rectangular-array/op_02_pockets.png)

![Op 3 — 12x Mounting Holes](../images/samples/batch-rectangular-array/op_03_drill.png)

![Op 4 — 6x Outer Contours with Shared Holding Bridges](../images/samples/batch-rectangular-array/op_04_contour_shared_tabs.png)

---

## Headless CLI Equivalent

```bash
chipcutter generate-sample-step /tmp/batch_clamp.step --tutorial batch-rectangular-array --project-out /tmp/batch_plate.chip.toml
chipcutter validate /tmp/batch_plate.chip.toml --json
chipcutter simulate /tmp/batch_plate.chip.toml --json
chipcutter build /tmp/batch_plate.chip.toml -o /tmp/batch_plate_gcode --post grbl
```
