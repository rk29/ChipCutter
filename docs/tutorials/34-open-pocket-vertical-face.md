[<- Back to Tutorials Index](README.md)

# Tutorial 34: Open 2D Pocketing from a Single Vertical Face

## 1. Goal & What You'll Learn

A classic CNC shop task is rounding off the square end of saw-cut flat bar stock—or knocking down an open vertical shoulder step—where there is **no horizontal pocket floor** to click on the outside of the part. Traditionally, machinists had to draw throwaway 2D construction sketches around the bar corners just to give a `2D Pocket` or `2D Adaptive` operation a closed boundary.

In ChipCutter, you can click **a single vertical face** directly—planar, convex cylindrical, concave cylindrical, or vertical extruded—and ChipCutter automatically builds the exact stock-bounded open clearing cavity on the air side of that wall.

In this tutorial you will learn how to:

1. **Pick a single convex cylindrical vertical face** (`R15.0 mm` bar end) inside **`2D Adaptive`** so ChipCutter partitions the XY stock half-space, enters in free air outside the bar, and applies tangent overrun past both edges for **zero corner cusps**.
2. **Inspect the live 3D teal open-pocket clearing preview** and the `Vertical Wall #...` readout on the Operation Inspector's **`[Geometry]`** tab before generating toolpaths.
3. **Compare `2D Adaptive` vs. `2D Pocket (Contour Parallel)`** by clearing a second vertical feature on the same part—a single vertical planar `-X` shoulder wall overlooking a `6.0 mm` open step—with automatic `FromSelection` Top/Bottom Z height inference.
4. **Verify zero corner cusps, zero rapid collisions, and zero target part gouges** in 3D simulation, and reproduce the exact workflow headlessly with `chipcutter`.

![Vertical-Face Bar Rounding & Open Step — Finished Simulation](../images/samples/vertical-wall-bar-rounding/hero.png)

---

## 2. Prerequisites & Starter Project

Launch the built-in showcase project directly from the Sample Projects Gallery (`File -> Sample Projects Gallery...`) or from your terminal:

```bash
# Open the complete seeded sample project:
chip-gui --sample vertical-wall-bar-rounding

# Or open the bare starter STEP solid to program both operations from scratch:
chip-gui docs/tutorials/assets/34-vertical-wall-bar.step
```

Starter asset on disk:
- [`assets/34-vertical-wall-bar.step`](assets/34-vertical-wall-bar.step) — `80 × 30 × 14 mm` 6061-T6 aluminum stepped rounded-end bar (`R15.0 mm` convex semicircular `+X` nose + `18 × 30 × 6 mm` open step shoulder at `X = 18.0 mm`).

*(See also [Sample Gallery: Vertical-Face Bar Rounding & Open Step](../samples/vertical-wall-bar-rounding.md).)*

---

## 3. Step-by-Step GUI Walkthrough

### Step 1 — Configure Exact Saw-Cut Rectangular Bar Stock

1. Open `chip-gui --sample vertical-wall-bar-rounding` (or import [`assets/34-vertical-wall-bar.step`](assets/34-vertical-wall-bar.step) into a new project with **Aluminum 6061-T6** selected as the workpiece material).
2. In the left **CAM Browser**, click **`Setup 1 (G54 — Rectangular Bar Stock)`** and open the **`[Stock]`** tab.
3. Confirm **`Relative Size Box`** with **`0.0 mm`** XY, Top, and Bottom offsets so the raw stock matches an exact **`80 × 30 × 14 mm`** saw-cut flat bar:
   - At the `+X` end (`X = 65..80 mm`), the two square bar corners protrude outside the `R15.0 mm` semicircular nose.
   - At the `-X` end (`X = 0..18 mm`, `Z = 8..14 mm`), solid bar material sits directly above the `Z = 8.0 mm` step shelf.

---

### Step 2 — Round the `+X` Bar End by Picking ONLY the Single Convex Cylindrical Face

1. Click **`+ Adaptive`** in the top toolbar (or select **Op 1: `Round +X Bar End (Single Convex Cylindrical Face)`** in the seeded sample).
2. On the **`[Tool]`** tab, pick the **`Ø6.0 mm` 3FL Carbide Flat Endmill** (`T1`) with its matched **Aluminum 6061** preset.
3. Switch to the **`[Geometry]`** tab:
   - Ensure the pick mode is **`Planar Faces`** (whose tooltip confirms it accepts horizontal planar floors, angled chamfer faces, **and vertical planar or cylindrical faces for open 2D pockets**).
   - Click **only the single `R15.0 mm` convex cylindrical `+X` end face** in the 3D viewport.
   - Check the extracted feature readout under **`Selected Geometry`**:
     `Vertical Wall #<id> (Convex Cylindrical, Open Pocket): len=47.12 mm, Z=-14.00..0.00 mm`.
   - Look at the 3D viewport: ChipCutter immediately renders a **live teal open-pocket clearing preview** spanning the air side of the semicircular wall out to the rectangular stock corners, with smooth tangential overrun past `Y = ±15.0 mm`.
4. Check the **`[Heights]`** tab:
   - Leave both **`Top Height`** and **`Bottom Height`** set to **`From Selection`** (`0.0 mm` offset). ChipCutter automatically infers the exact vertical Z span of the cylindrical wall (`Z = 0.0 mm` down to `Z = -14.0 mm`).
5. On the **`[Passes]`** tab:
   - Set **`Optimal Load = 1.2 mm`** (`20%` of tool diameter for constant-engagement trochoidal cuts).
   - Enable **`Multiple Depths`** with **`Max Stepdown = 3.5 mm`** (`4` even axial passes through the `14.0 mm` bar).
   - Set **`Radial Stock to Leave = 0.0 mm`** and **`Axial Stock to Leave = 0.0 mm`** to finish cleanly to the `R15.0 mm` nose.

![Op 1 [Geometry] — Single Convex Cylindrical Vertical Face & Live Teal Open-Pocket Preview](../images/tutorials/34-open-pocket-vertical-face/01-vertical-cyl-geometry-preview.png)

![Op 1 [Passes] — 2D Adaptive Free-Air Entry & Tangent Overrun Rounding Toolpath](../images/tutorials/34-open-pocket-vertical-face/02-adaptive-bar-rounding-passes.png)

> [!TIP]
> **Why Zero Corner Cusps Happen Automatically:** When rounding a convex vertical cylinder out of rectangular bar stock, stopping the cutter centerline at the `±90°` tangency points leaves tiny triangular burrs along the bar's `±Y` sides. ChipCutter automatically extends convex cylindrical walls tangentially past the stock boundary before closing the air-side clearing region, so the endmill rolls smoothly off both sides of the bar with zero cusp!

---

### Step 3 — Clear the `-X` Step Shoulder by Picking ONLY the Single Vertical Planar Face

1. Click **`+ Op... -> 2D Pocket`** (or select **Op 2: `Clear -X Step Shoulder (Single Vertical Planar Face)`** in the seeded sample).
2. Keep the same **`Ø6.0 mm` 3FL Flat Endmill** (`T1`, zero tool change).
3. On the **`[Geometry]`** tab with **`Planar Faces`** active, click **only the single vertical planar shoulder wall** at `X = 18.0 mm` (`Z = 8..14 mm`, outward normal `-X`):
   - Confirm the readout shows `Vertical Wall #<id> (Planar/Extruded, Open Pocket): len=30.00 mm, Z=-6.00..0.00 mm`.
   - Notice that you did **not** need to pick the horizontal shelf below it—ChipCutter partitions the stock on the `-X` air side of the wall, extends open edges into free air, and subtracts the solid part Z-slab so the `X > 18.0 mm` upper body and `Z < 8.0 mm` shelf are never gouged.
4. Leave **`[Heights]`** at **`Top = From Selection`** (`0.0 mm`) and **`Bottom = From Selection`** (`-6.0 mm`).
5. On the **`[Passes]`** tab:
   - Choose **`Strategy = Contour Parallel`** (try switching between **`Contour Parallel`**, **`Zig-Zag`**, and **`Adaptive`** to compare how each strategy enters from free air outside `X = 0` and steps inward to finish the `X = 18.0 mm` wall!).
   - Set **`Stepover = 2.7 mm`** (`45%` of cutter diameter) and **`Max Stepdown = 2.0 mm`** (`3` passes down to `-6.0 mm`).

![Op 2 [Geometry] — Single Vertical Planar Shoulder Face & Contour Parallel Open Pocket](../images/tutorials/34-open-pocket-vertical-face/03-planar-shoulder-geometry.png)

---

## 4. Key Parameters & Engineering Takeaways

| Feature / Parameter | Recommended Setting | Why It Matters |
|---|---|---|
| **Face Orientation Guard** | Strictly vertical walls (`|n·Z| <= sin(2°)`) | Sloped or drafted faces are explicitly rejected with a clear diagnostic (`UnsupportedPocketFaceOrientation`) instead of silently producing a distorted 2D projection. Use `Adaptive3D` / `Waterline3D` for drafted walls. |
| **Multi-Face Wall Chains** | Pick 1 face or chain adjacent vertical faces | Connected vertical walls (for example, a planar wall tangent to a cylindrical fillet and another planar wall) stitch automatically into a single continuous air-side open-pocket region. |
| **Heights (`From Selection`)** | `Top = From Selection`, `Bottom = From Selection` | Automatically tracks the exact vertical Z span of the picked wall face (and updates associatively if the CAD model is revised). |
| **Strategy Choice** | `2D Adaptive` vs. `Contour Parallel` vs. `Zig-Zag` | Use **`2D Adaptive`** for deep full-height bar rounding (`3.5 mm+` axial depth, constant chip load); use **`Contour Parallel`** or **`Zig-Zag`** for shallow open shoulders where fast parallel sweeps shine. |
| **Anti-Gouge Z-Slab Subtraction** | Automatic | Any solid part geometry intersecting the operation's `[bottom_z, top_z]` slab is subtracted from the air-side clearing region so adjacent walls or bosses cannot be clipped. |

---

## 5. Generate (`Ctrl+G`) & 3D Simulation Verification

1. Press **`Ctrl+G`** to generate both operations.
2. Open the bottom **`[Simulation]`** tab and scrub playback from `0%` to `100%` (or run **`Tri-Dexel`** from `Settings -> Simulation` to inspect the vertical cylindrical wall in full 3D):
   - Watch **Op 1** plunge safely in free air outside the `+X` stock corners, peel away both rectangular corners in smooth constant-engagement arcs, and roll tangentially off `Y = ±15.0 mm` leaving **zero corner cusps**.
   - Watch **Op 2** enter from free air outside `X = 0` and clear the `6.0 mm` open shoulder cleanly to `X = 18.0 mm`.
   - Confirm **`0 Crashes`**, **`0 Rapid Collisions`**, and **`0 Gouges`** (`0.000 mm` heightmap RMS error!).

![3D Simulation — Finished Rounded Bar End & Planar Step Shoulder (0 Crashes, 0 Gouges)](../images/tutorials/34-open-pocket-vertical-face/04-bar-rounding-simulation.png)

---

## 6. Post-Processing (`GRBL` & `LinuxCNC`) & Troubleshooting

1. Switch to the **`[G-Code Preview]`** tab and select **`linuxcnc`** or **`grbl`**:
   - Both operations share **`T1` (`Ø6.0 mm` 3FL Flat Endmill)**, producing a single continuous tool program with zero tool changes.
   - Verify smooth **`G2`/`G3` `I` `J`** circular arc interpolation around the `R15.0 mm` rounded nose.

![LinuxCNC G-Code Preview — Smooth G2/G3 Circular Arc Interpolation Around the R15 Bar End](../images/tutorials/34-open-pocket-vertical-face/05-gcode-preview.png)

### Troubleshooting

- **"Validation says my selected face is sloped / unsupported for 2D Pocket."** — Vertical-face open pocketing requires faces whose surface normal is horizontal within `2°`. For drafted, tapered, or freeform walls, use **`3D Adaptive`** (`Tutorial 08`) or **`3D Waterline`** instead.
- **"I selected a concave fillet wall inside a corner notch—will the tool plunge inside the stock?"** — No: ChipCutter detects concave vertical arcs, extends the notch mouth rays outward into free air, and always orders open-air entries outside solid stock before advancing toward the wall.
- **"Can I combine single-vertical-face open pocketing with an imported `.stl` mesh?"** — Yes! When an imported watertight `.stl` contains a vertical planar wall or rounded cylindrical bar end, ChipCutter's mesh 2.5D feature extractor recovers that vertical face automatically so you can select it identically to a STEP face—see [Tutorial 35](35-stl-mesh-25d-machining.md).

---

## 7. Headless CLI Equivalent (`chipcutter`)

Reproduce the full generation, face inspection, single-face selection, validation, simulation, and G-code build from your terminal:

```bash
# 1. Generate the starter STEP and seeded project
chipcutter generate-sample-step /tmp/34-vertical-wall-bar.step \
  --tutorial vertical-wall-bar-rounding \
  --project-out /tmp/bar_rounding.chip.toml

# 2. Inspect the STEP faces (locate the R15 convex cylinder & X=18 vertical shoulder)
chipcutter inspect /tmp/34-vertical-wall-bar.step --json

# 3. (Optional) Author a fresh project from scratch and bind a single vertical face via --faces
chipcutter project new /tmp/bar_from_scratch.chip.toml \
  --model /tmp/34-vertical-wall-bar.step \
  --machine generic --material aluminum-6061-t6 --json
chipcutter op add /tmp/bar_from_scratch.chip.toml \
  --setup 0 --id op_round_end --name "Round +X Bar End" \
  --strategy adaptive-2d --tool t1_6mm_flat_3fl --preset auto \
  --top from_selection --bottom from_selection \
  --multiple-depths true --stepdown 3.5 --json
# Pass the vertical cylinder face_id printed by `chipcutter inspect --json` (e.g. face 7):
chipcutter op select /tmp/bar_from_scratch.chip.toml \
  --op op_round_end --faces 7 --json

# 4. Validate (0 errors, 0 warnings, 0 physics alerts), simulate, and build G-code
chipcutter validate /tmp/bar_rounding.chip.toml --strict-physics --json
chipcutter simulate /tmp/bar_rounding.chip.toml --engine tri-dexel --json
chipcutter build /tmp/bar_rounding.chip.toml -o /tmp/bar_rounding_gcode --post linuxcnc
```

---

## Next Steps

- Continue to [Tutorial 35: Direct 2.5D Machining on STL & Triangle Meshes](35-stl-mesh-25d-machining.md) to machine flat Z-planes, cylindrical holes, and exact `G2`/`G3` arc outer silhouettes directly on imported `.stl` meshes—and combine STL feature extraction with single-vertical-face open pocketing!
- Revisit [Tutorial 03: 2D Pocket (Multi-Island & Open-Shoulder)](03-2d-pocket.md) and [Tutorial 05: 2D Adaptive Clearing & 2.5D Rest Machining](05-adaptive-rest-machining.md).
