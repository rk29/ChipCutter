[<- Back to Tutorials Index](README.md)

# Tutorial 35: Direct 2.5D Machining on STL & Triangle Meshes

## 1. Goal & What You'll Learn

Triangle meshes (`.stl`, `.obj`, `.3mf`) are notoriously frustrating in traditional CAM: because an STL stores only flat triangles with no analytic planes, cylinders, or circular arcs, machinists are usually forced to either reverse-engineer the part back into CAD or run slow 3D ball-endmill raster surfacing over simple flat brackets and drilled holes.

ChipCutter solves this with a built-in, zero-dependency pure-Rust **STL/mesh 2.5D feature extractor**. Whenever you import a watertight prismatic mesh (up to `250,000` triangles), ChipCutter automatically segments it into selectable horizontal and vertical planar faces, internal cylindrical holes, external cylindrical bosses and rounded ends, shared boundary loops, and exact analytic line/arc edges—so you can program fast, arc-accurate **2.5D CAM directly on the STL** with **zero STEP B-Rep bodies**.

In this tutorial you will learn how to:

1. **Import a watertight binary `.stl` bracket** and inspect its automatically extracted planar faces, internal holes (`2× Ø6.0 mm` + `1× Ø12.0 mm`), external cylindrical rounded end (`Ø60.0 mm` / `R30.0 mm`), and analytic line/arc edges in the **Model Inspector**, **Entity Inspector**, and `chipcutter inspect --json`.
2. **Program a complete 5-operation 2.5D job directly on the STL:** `Facing` (top Z-plane), `2D Adaptive` (recessed pocket floor), `DrillBore` deep peck drilling (`2× Ø6.0 mm` holes), `Helical Bore` (`Ø12.0 mm` pivot bore), and `2D Contour + Holding Tabs` on the exact arc-preserving outer silhouette.
3. **Combine STL 2.5D feature extraction with single-vertical-face open pocketing** by clicking the extracted external `R30.0 mm` cylindrical nose face directly on the STL.
4. **Verify true `G2`/`G3` circular arcs in G-code** and **`0 Crashes` / `0 Gouges`** in Tri-Dexel 3D simulation.

![Prismatic STL Bracket (2.5D Feature Extraction) — Finished Simulation](../images/samples/stl-prismatic-25d/hero.png)

---

## 2. Prerequisites & Starter Project

Launch the built-in STL 2.5D showcase directly from the Sample Projects Gallery (`File -> Sample Projects Gallery...` under **`3D Meshes`**) or from your terminal:

```bash
# Open the complete 5-operation 2.5D STL sample project:
chip-gui --sample stl-prismatic-25d

# Or open the raw binary .stl directly to inspect & program it from scratch:
chip-gui docs/tutorials/assets/35-stl-prismatic-25d.stl
```

Starter asset on disk:
- [`assets/35-stl-prismatic-25d.stl`](assets/35-stl-prismatic-25d.stl) — `96 × 60 × 14 mm` watertight binary `.stl` rounded-end mounting bracket with a `30 × 36 × 6 mm` recessed pocket (`Z = 8.0 mm`), `2× Ø6.0 mm` mounting through-holes, `1× Ø12.0 mm` pivot through-bore, and a tangent `R30.0 mm` semicircular `+X` end.

*(See also [Sample Gallery: Prismatic STL Bracket (2.5D Feature Extraction)](../samples/stl-prismatic-25d.md).)*

---

## 3. Step-by-Step GUI Walkthrough

### Step 1 — Inspect Auto-Extracted 2.5D Features in Model Inspector & Entity Inspector

1. Launch `chip-gui --sample stl-prismatic-25d` (or drag [`assets/35-stl-prismatic-25d.stl`](assets/35-stl-prismatic-25d.stl) into ChipCutter).
2. In the left **CAM Browser**, click **`stl_prismatic_25d.stl`** under **`Models`** to open the **Model Inspector**.
3. Review both the raw mesh diagnostics and the **Extracted 2.5D Features** summary:
   - **Mesh Diagnostics:** `Watertight (0 open boundary edges, 0 non-manifold edges)`, dimensions `96.00 × 60.00 × 14.00 mm`.
   - **Planar Faces:** Horizontal flat Z-planes (top deck `Z = 14.0 mm`, recessed pocket floor `Z = 8.0 mm`, bottom base `Z = 0.0 mm`) plus vertical planar walls.
   - **Internal Cylindrical Holes:** `2× Ø6.00 mm` mounting holes at `(56, 15)` & `(56, 45)` and `1× Ø12.00 mm` pivot bore at `(76, 30)`—fitted analytically with Kasa + Gauss-Newton circle refinement!
   - **External Cylindrical Faces:** `1× Ø60.00 mm` (`R30.00 mm`) convex vertical cylinder forming the rounded `+X` nose.
   - **Analytic Edges & Loops:** Exact line and circular-arc boundary edges shared across adjacent segmented faces.
4. Click any flat face, cylindrical hole wall, or edge directly in the 3D viewport and open the **Entity Inspector**—per-entity Face, Edge, and Loop inspection works identically to a STEP B-Rep solid!

![Model Inspector — Watertight STL Diagnostics & Auto-Extracted 2.5D Features](../images/tutorials/35-stl-mesh-25d-machining/01-stl-model-inspector-features.png)

---

### Step 2 — Face the Top Deck & Pocket the Recessed Cavity Directly on STL Planes

1. Review **Setup 1 (`G54 — Prismatic STL 2.5D`)**: **`Relative Size Box`** stock with **`3.0 mm`** XY margin and **`1.0 mm`** top allowance (`102 × 66 × 15 mm` 6061-T6 aluminum billet).
2. **Op 1 (`Face Top Deck (STL Z-Plane)`):**
   - Strategy: **`Facing`**, **`Ø38.0 mm` Face Mill (`T7`)**, `Top = Stock Top` (`0.0 mm`) -> `Bottom = Model Top` (`-1.0 mm`), `Multiple Depths` at `0.5 mm` stepdown (`2` light passes keeping spindle load well inside the safe green band).
3. **Op 2 (`Pocket Recessed Cavity (STL Floor Plane)`):**
   - Strategy: **`2D Adaptive`**, **`Ø6.0 mm` 3FL Flat Endmill (`T1`)**.
   - On the **`[Geometry]`** tab, click the **auto-detected horizontal pocket floor face at `Z = 8.0 mm`** right on the STL mesh!
   - **`[Heights]`:** `Top = Model Top`, `Bottom = From Selection` (`-7.0 mm` WCS, `6.0 mm` pocket depth).
   - **`[Passes]`:** `Optimal Load = 1.2 mm`, `Max Stepdown = 3.0 mm`, `0.0 mm` radial/axial stock to leave.

![Op 2 [Geometry] — Selecting the Auto-Detected Flat Z-Plane Pocket Floor on the Binary STL](../images/tutorials/35-stl-mesh-25d-machining/02-stl-pocket-floor-geometry.png)

---

### Step 3 — Drill `2× Ø6mm` Holes & Helical-Bore the `Ø12mm` Pivot Hole from STL Cylinders

1. **Op 3 (`Drill 2x Ø6mm Mounting Holes (STL Cylinders)`):**
   - Strategy: **`Drill / Bore`** (`Drill` mode, **`Deep Peck (G83)`**, `Peck Depth = 3.0 mm`, `Tip Breakthrough = 0.5 mm`), **`Ø6.0 mm` 118° Stub Drill (`T6`)**.
   - On **`[Geometry]`**, pick one of the `Ø6.0 mm` internal STL hole cylinders and click **`+ Same Ø`** (or pick both) to batch-select both mounting holes automatically!
2. **Op 4 (`Helical Bore Ø12mm Pivot Hole (STL Cylinder)`):**
   - Strategy: **`Drill / Bore`** (**`Helical Bore`** mode, `Pitch = 1.0 mm/rev`, **`Inner-Arc Feed Comp`** enabled, **`Floor Finish Pass`** enabled), **`Ø6.0 mm` 3FL Flat Endmill (`T1`)**.
   - Pick the **`Ø12.0 mm`** internal cylindrical STL hole at `(76, 30)`—ChipCutter generates exact concentric helical arcs rather than faceted polygon segments.

![Op 4 [Passes] — Helical Bore Inside the Auto-Detected Ø12mm Internal STL Cylinder](../images/tutorials/35-stl-mesh-25d-machining/03-stl-holes-drill-bore.png)

---

### Step 4 — Profile the Exact Arc-Preserving STL Outer Silhouette with Holding Tabs

1. Select **Op 5 (`Outer Silhouette + Tabs (Arc-Preserving STL)`)** (`2D Contour`, **`Ø6.0 mm` 3FL Flat Endmill (`T1`)**).
2. On **`[Geometry]`**, the operation uses **`Part Outer Silhouettes`**:
   - Because ChipCutter preserves segmented faces, loops, and fitted circular arcs across its B-Rep silhouette extractor even when `doc.bodies` is empty, the outer silhouette of `stl_prismatic_25d.stl` is recovered as **3 exact straight segments + 1 exact `R30.0 mm` semicircular arc**!
3. On **`[Passes]`**:
   - `Compensation = Left (Climb)`, `Multiple Depths` at `2.0 mm` stepdown (`7` clean axial steps).
   - **`Holding Tabs`:** Enabled, `Automatic Count = 4`, `Width = 8.0 mm`, `Height = 2.5 mm`, **`Triangular (25° ramp)`** profile.

![Op 5 [Passes] — Exact Arc-Preserving STL Outer Silhouette & Triangular Holding Tabs](../images/tutorials/35-stl-mesh-25d-machining/04-stl-outer-contour-tabs.png)

---

### Step 5 (Bonus Synergy) — Single-Vertical-Face Open Pocketing Directly on an STL!

Try combining **Tutorial 34** and **Tutorial 35** on this very same `.stl` mesh:

1. Add a **`2D Adaptive`** operation (`+ Adaptive`), pick **`Ø6.0 mm` Flat Endmill**, and on **`[Geometry]`** (`Planar Faces`) click the **external `R30.0 mm` convex cylindrical rounded nose** of `stl_prismatic_25d.stl`.
2. Watch ChipCutter recognize it as `Vertical Wall #<id> (Convex Cylindrical, Open Pocket)` and draw the exact live teal air-side bar-rounding clearing region—identical to a native STEP solid!
3. This works on any prismatic `.stl`, `.obj`, or `.3mf` bar, clevis, or bracket exported from mesh modelers or CAD tools without a STEP export option.

---

## 4. Key Parameters & Engineering Takeaways

| Feature / Concept | Behavior on Segmented Meshes | Machinist Benefit |
|---|---|---|
| **Auto Feature Extraction** | Enabled by default (`<= 250,000` triangles) for `.stl`, `.obj`, and `.3mf` | Zero setup overhead: prismatic meshes gain clickable planes, holes, bosses, and edges automatically on import. |
| **Normal-Covariance Axis + Kasa / Gauss-Newton Fit** | Snaps near-cardinal axes (`<= 0.15°`) and refines cylinder centers & radii analytically | Recovers true hole diameters (`Ø6.00 mm`, `Ø12.00 mm`) and outer nose arcs (`R30.00 mm`) with sub-micron circle residuals. |
| **Preserved Across Transforms & Patterning** | Segmented faces, loops, and edges survive `ModelTransform`, `Setup.model_transform`, mirror, rectangular/polar arrays, and sheet nesting | You can rescue a Y-Up STL (`Tutorial 16`), rotate it `90°`, or array it `3×2` and still drill/pocket every extracted feature! |
| **Exact Arc-Preserving Outer Silhouette** | `PartOuterSilhouettes` falls back cleanly to segmented mesh faces when `doc.bodies` is empty | `2D Contour` emits compact, smooth **`G2`/`G3`** circular arcs around rounded STL ends instead of stuttery short `G1` chords. |
| **Zero Triangle Double-Counting** | 3-axis Drop/Push-Cutter skips already-emitted mesh pick triangles | You can freely mix fast 2.5D operations and 3-axis `Adaptive3D` / `Parallel3D` / `Scallop3D` surfacing on the same hybrid STL part. |

---

## 5. Generate (`Ctrl+G`) & 3D Simulation Verification

1. Press **`Ctrl+G`** to generate all five 2.5D operations on the binary `.stl`.
2. Switch to **`[Simulation]`** and run **`Tri-Dexel`** (or **`Heightmap`**) to `100%`:
   - Confirm the top deck is faced flat, the recessed `30 × 36 mm` cavity is cleared cleanly to `Z = 8.0 mm`, both `Ø6.0 mm` holes and the `Ø12.0 mm` pivot bore pass cleanly through, and all `4` triangular holding tabs remain intact around the rounded `R30.0 mm` perimeter.
   - Confirm **`0 Crashes`**, **`0 Rapid Collisions`**, and **`0 Gouges`** (`<= 0.03 mm` Tri-Dexel max deviation on the 64-segment faceted STL wall).

---

## 6. Post-Processing (`G2`/`G3` Arc Output on STL) & Troubleshooting

1. Open **`[G-Code Preview]`** with **`grbl`** (split-by-tool `T7`, `T1`, `T6`) or **`linuxcnc`** (single ATC program):
   - Inspect **Op 4 (`Helical Bore`)** and **Op 5 (`Outer Silhouette + Tabs`)**—notice clean **`G2`/`G3` `I` `J`** circular arc commands generated directly from a raw binary `.stl` file!

![3D Simulation & GRBL G-Code Preview — Native G2/G3 Circular Arcs Generated Directly from Binary STL](../images/tutorials/35-stl-mesh-25d-machining/05-stl-25d-simulation-gcode.png)

### Troubleshooting

- **"My imported `.stl` didn't extract any cylindrical holes."** — Check two things in **Model Inspector**: (1) Confirm the mesh has `<= 250,000` triangles (decimate ultra-dense scanned meshes first); (2) Check that the STL was exported with reasonable chord resolution (`>= 16` segments per hole) and is not heavily decimated or sculpted/organic.
- **"An `.stl` came in 25.4× too small (or too large)."** — Remember `.stl` files are unitless! Switch **`Import Units`** from **`mm`** to **`in`** (or vice versa) in the **Model Inspector**, or pass `--unit in` to `chipcutter inspect` / `chipcutter import-mesh`.
- **"My STL part was exported Y-Up instead of Z-Up—do extracted features still work after rotating it?"** — Yes! Apply **`Y-Up -> Z-Up`** in **Setup Orientation** (`Setup.model_transform`) or **Model Orientation** (`ModelTransform`); segmented planar faces, holes, bosses, and outer silhouettes transform rigidly along with the mesh.

---

## 7. Headless CLI Equivalent (`chipcutter`)

Inspect any `.stl`, `.obj`, or `.3mf` file's extracted 2.5D features from the terminal (or an AI agent / CI script) with `chipcutter inspect --json`, then validate, simulate, and post-process the job:

```bash
# 1. Generate the starter binary .stl and seeded 5-operation 2.5D project
chipcutter generate-sample-step /tmp/35-stl-prismatic-25d.stl \
  --tutorial stl-prismatic-25d \
  --project-out /tmp/stl_prismatic_25d.chip.toml

# 2. Inspect extracted 2.5D features directly from the binary .stl (human-readable & JSON)
chipcutter inspect /tmp/35-stl-prismatic-25d.stl
chipcutter inspect /tmp/35-stl-prismatic-25d.stl --json
# JSON includes: horizontal_planar_faces, vertical_planar_faces, logical_hole_count,
# internal_holes[{face_id, diameter_mm, center_mm, axis}], external_cylinders[...],
# loop_count, line_edges, arc_edges!

# 3. Validate (0 errors, 0 warnings, 0 physics alerts), simulate in Tri-Dexel, and build G-code
chipcutter validate /tmp/stl_prismatic_25d.chip.toml --strict-physics --json
chipcutter simulate /tmp/stl_prismatic_25d.chip.toml --engine tri-dexel --json
chipcutter build /tmp/stl_prismatic_25d.chip.toml -o /tmp/stl_25d_gcode --post grbl
```

---

## Next Steps

- Revisit [Tutorial 34: Open 2D Pocketing from a Single Vertical Face](34-open-pocket-vertical-face.md) to practice single-face bar rounding and vertical planar shoulder clearing on both STEP solids and segmented STL meshes.
- Explore [Tutorial 16: Rotating, Laying Flat, Scaling, & Moving STEP & STL Models](16-model-orientation-positioning.md) and [Tutorial 33: Scriptable Headless CLI Project Authoring & CI/Batch Automation](33-scriptable-cli-project-authoring.md) to automate STL inspection and 2.5D CAM authoring in CI pipelines.
