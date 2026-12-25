[<- Back to Sample Projects Gallery](README.md)

# Prismatic STL Bracket (2.5D Feature Extraction)

**Category:** 3D Meshes (`STL` / `OBJ` / `3MF`) · **Material:** Aluminum 6061-T6 (`aluminum-6061-t6`) · **Setups:** 1 (`G54`) · **Operations:** 5

```bash
chip-gui --sample stl-prismatic-25d
```

![Prismatic STL Bracket — Pure-Rust STL 2.5D Feature Extraction Simulation](../images/samples/stl-prismatic-25d/hero.png)

## Overview & What It Demonstrates

When a customer or CAD export gives you only a triangle-mesh **`.stl`** file (with **zero STEP B-Rep bodies**), ChipCutter's pure-Rust **mesh 2.5D feature extractor** automatically segments watertight prismatic meshes into selectable flat Z-planes, internal cylindrical holes, external cylindrical bosses/rounded ends, and exact arc-preserving outer silhouettes. This `96 × 60 × 14 mm` binary `.stl` rounded-end mounting bracket is machined end-to-end with five fast 2.5D operations—no slow 3D raster surfacing required:

| # | Operation | Strategy | Cutter & Preset | Highlights |
|---|---|---|---|---|
| 1 | **Face Top Deck (STL Z-Plane)** | `Facing` | `Ø38.0 mm` Face Mill · `Aluminum 6061` | Skims `1.0 mm` top stock allowance in two `0.5 mm` passes down to the extracted flat STL top deck (`Z = 14.0 mm`) |
| 2 | **Pocket Recessed Cavity (STL Floor Plane)** | `2D Adaptive` | `Ø6.0 mm` 3FL Flat Endmill · `Aluminum 6061` | Selects the auto-detected flat Z-plane floor (`Z = 8.0 mm`) directly on the STL mesh to clear the `30 × 36 × 6 mm` recessed pocket |
| 3 | **Drill 2x Ø6mm Mounting Holes (STL Cylinders)** | `DrillBore` (`DeepPeck`) | `Ø6.0 mm` 118° Stub Drill · `Aluminum 6061` | Auto-extracted internal cylindrical STL holes at `(56, 15)` & `(56, 45)` drive native `G83` deep-peck drilling cycles |
| 4 | **Helical Bore Ø12mm Pivot Hole (STL Cylinder)** | `DrillBore` (`HelicalBore`) | `Ø6.0 mm` 3FL Flat Endmill · `Aluminum 6061` | Auto-extracted `Ø12.0 mm` internal STL cylinder at `(76, 30)` drives helical boring with inner-arc feed compensation and a floor cleanup pass |
| 5 | **Outer Silhouette + Tabs (Arc-Preserving STL)** | `Contour2D` (`PartOuterSilhouettes`) | `Ø6.0 mm` 3FL Flat Endmill · `Aluminum 6061` | Extracts the exact arc-preserving outer profile (`3` straight walls + `R30.0 mm` semicircular nose emitting true `G2`/`G3` arcs) with `4` triangular holding tabs |

- **Zero STEP Required:** Open the **Model Inspector** or **Entity Inspector**—or run `chipcutter inspect <file.stl> --json`—to see horizontal/vertical planar face counts, fitted internal hole diameters & centers, external cylindrical bosses, and analytic line/arc edges recovered directly from the binary `.stl`.
- **Exact Arcs in G-Code:** Because cylindrical walls and boundary loops are analytically fitted rather than faceted, the `R30.0 mm` rounded bracket nose and `Ø12.0 mm` pivot bore emit compact, smooth `G2`/`G3` arc moves.

### Progressive Operation Captures

![Op 1 — Face Top Deck on STL Z-Plane](../images/samples/stl-prismatic-25d/op_01_face_stl_top.png)

![Op 2 — Pocket Recessed Cavity on Auto-Detected STL Floor Plane](../images/samples/stl-prismatic-25d/op_02_pocket_stl_cavity.png)

![Op 3 — Drill 2x Ø6mm Auto-Detected STL Mounting Holes](../images/samples/stl-prismatic-25d/op_03_drill_stl_mount_holes.png)

![Op 4 — Helical Bore Ø12mm Auto-Detected STL Pivot Hole](../images/samples/stl-prismatic-25d/op_04_bore_stl_pivot.png)

![Op 5 — Outer Silhouette Contour + Triangular Tabs with G2/G3 Arcs](../images/samples/stl-prismatic-25d/op_05_contour_stl_outer.png)

---

## Headless CLI Equivalent

```bash
chipcutter generate-sample-step /tmp/stl_prismatic_25d.stl --tutorial stl-prismatic-25d --project-out /tmp/stl_25d.chip.toml
chipcutter inspect /tmp/stl_prismatic_25d.stl --json
chipcutter validate /tmp/stl_25d.chip.toml --json
chipcutter simulate /tmp/stl_25d.chip.toml --engine tri-dexel --json
chipcutter build /tmp/stl_25d.chip.toml -o /tmp/stl_25d_gcode --post grbl
```

See also [Tutorial 35: Direct 2.5D Machining on STL & Triangle Meshes](../tutorials/35-stl-mesh-25d-machining.md).
