[<- Back to Tutorials Index](README.md)

# Tutorial 32: Parametric 2D Sketching, Unit-Aware `.3mf` Meshes, & Cubic-Bézier `.svg` Import

## 1. Goal & What You'll Learn

You do not need an external 3D CAD suite to produce clean, accurate CNC parts in ChipCutter. Whether you are authoring a parametric instrument faceplate directly inside ChipCutter, surfacing a sculpted **`.3mf`** mesh exported from a slicer or 3D modeling tool, or machining decorative **`.svg`** vector artwork from Inkscape/Illustrator, ChipCutter preserves exact `f64` analytic curves and circular **`G2`/`G3`** arcs all the way to G-code.

In this three-part tutorial you will practice:

1. **Part A — Parametric 2D Sketch Authoring (`--sample nameplate`):** Creating expression-driven **`Rectangle`** (with corner radius `R10`), **`Circle`**, **`Slot`**, and **`PointPattern`** (`6×` Bolt Circle) primitives, plus **TrueType** outline text (`DejaVu Sans Bold` with automatic counter-islands) and **Hershey** 1-pass single-line engraving.
2. **Part B — Unit-Aware `.3mf` Mesh Surfacing (`--sample mesh-3mf-bracket`):** Importing millimeter or inch `.3mf` OPC packages with automatic XML unit metadata detection, watertightness verification, and `Adaptive3D` + `Scallop3D` surfacing bounded by **`Model Silhouette`**.
3. **Part C — `.svg` `96 DPI` Cubic-Bézier Biarc Import (`--sample svg-badge`):** Importing Inkscape/Illustrator `.svg` paths with automatic cubic-Bézier-to-biarc fitting, even-odd counter-island classification, sub-layer batch mapping, and compact `G2`/`G3` arc G-code output.

![Engraved Nameplate — Finished Simulation](../images/samples/nameplate/hero.png)

---

## 2. Prerequisites & Starter Projects

Launch any of the three built-in showcases directly, or start from the checked-in starter files in `docs/tutorials/assets/`:

```bash
# Part A — Parametric 2D Sketching + Dual-Mode Typography (Pure-2D):
chip-gui --sample nameplate

# Part B — Unit-Aware .3mf Sculpted Mounting Bracket:
chip-gui --sample mesh-3mf-bracket
# (Or open the starter file directly: chip-gui docs/tutorials/assets/08-bracket.3mf)

# Part C — Pure-2D 96 DPI Cubic-Bézier .svg Badge Sign:
chip-gui --sample svg-badge
# (Or open the starter file directly: chip-gui docs/tutorials/assets/13-badge-logo.svg)
```

Starter assets on disk:
- [`assets/08-bracket.3mf`](assets/08-bracket.3mf) — `80 × 56 × 20 mm` watertight millimeter `.3mf` sculpted bracket.
- [`assets/13-badge-logo.svg`](assets/13-badge-logo.svg) — `96 DPI` W3C `.svg` emblem badge with cubic Bézier curves and nested counter-islands.

*(See also [Sample Gallery: Engraved Nameplate](../samples/nameplate.md), [Sculpted Mount Bracket (3MF)](../samples/mesh-3mf-bracket.md), and [Pure-2D SVG Badge Sign](../samples/svg-badge.md).)*

---

## 3. Step-by-Step GUI Walkthrough

### Part A — Authoring Parametric 2D Sketches from Scratch (`--sample nameplate`)

1. Launch `chip-gui --sample nameplate` (or choose **`New Pure-2D Parametric Sketch`** from the Welcome Overlay to draw along from a blank `120 × 60 × 6 mm` aluminum/acrylic sheet).
2. In the left **CAM Browser**, click the **`Nameplate`** sketch under **`Sketches`** to open the **Sketch Inspector**.
3. Inspect each parametric entity type — notice that every coordinate, width, radius, and angle field accepts mixed units (`1/4 in`, `10 mm`) and math expressions:
   - **`Rectangle` (`OUTLINE`):** Centered at `(0, 0)`, `Corner Radius = 10.0 mm` — generates exact analytic lines and `R10` circular fillet arcs (`G2`/`G3`).
   - **`Circle` (`WINDOW`):** `Ø22.0 mm` circular gauge window cutout.
   - **`PointPattern` / Bolt Circle (`HOLES`):** `6×` evenly spaced `Ø6.0 mm` flange bolt-circle holes driven by **`BCD`**, **`Hole Ø`**, **`Count`**, and **`Start Angle`**.
   - **`Slot` (optional):** Try clicking **`+ Slot`** to add a parametric stadium slot (`Center-to-Center` or `Overall Length`, `Width`, and `Angle`).
   - **TrueType Outline Typography (`LOGO`):** Text `"CHIP"` rendered with bundled **`DejaVu Sans Bold`** converts glyph contours into closed `ArcPolyline2D` loops and automatically classifies interior counter-islands (such as the closed hole inside **`P`**) so **Op 3 (`2D Pocket`)** pockets cleanly around the counter-island!
   - **Hershey Single-Line Engraving (`SERIAL`):** Text `"S/N 2026-08"` rendered with a Hershey vector stroke font (`Simplex`, `Duplex`, `Mono`, or `Script`) emits open centerline strokes machined in one crisp pass by **Op 4 (`Chamfer / Curve Trace` in `Curve Trace` mode)**.
4. Edit any entity value live (for example change `"S/N 2026-08"` or adjust the bolt-circle hole count) and watch the planar regions rebuild immediately and mark only dependent operations `Dirty`.

![Parametric 2D Sketch Inspector & Orthographic Sketch View — Nameplate Layout](../images/tutorials/32-parametric-sketching-3mf-svg/01-parametric-sketch-editor.png)

![Dual-Mode TrueType Outline & Hershey Single-Line Typography Simulation](../images/tutorials/32-parametric-sketching-3mf-svg/02-nameplate-typography-sim.png)

![Operation 3 — Outline Text 'CHIP' Pocket](../images/samples/nameplate/op_03_logo_text.png)

![Operation 4 — 1-Pass Serial 'S/N 2026-08' Trace](../images/samples/nameplate/op_04_serial_trace.png)

---

### Part B — Unit-Aware `.3mf` Mesh Surfacing (`--sample mesh-3mf-bracket`)

1. Open `chip-gui --sample mesh-3mf-bracket` (or drag-and-drop [`assets/08-bracket.3mf`](assets/08-bracket.3mf) into ChipCutter).
2. Unlike unitless `.stl` files where you must guess whether coordinates are millimeters or inches, `.3mf` OPC ZIP packages embed an explicit `unit="millimeter"` (or `inch`, `centimeter`, `meter`) attribute in `3D/3dmodel.model`:
   - Open **Model Inspector** on `08-bracket.3mf`: confirm **`Import Units = Auto (mm)`**, dimensions **`80.00 × 56.00 × 20.00 mm`**, **`3,296` triangles**, and **`Watertight (0 open boundary edges)`**.
3. Review the two 3-axis surfacing operations built directly on the exact `f64` `MeshBvh`:
   - **Op 1 — 3D Adaptive Roughing (`Ø6 mm` Flat):** Roughs the `84 × 60 × 21 mm` raw billet down to the `Z = 8.0 mm` flange deck (`4.0 mm` rough / `2.0 mm` fine stepdowns, `0.4 mm` radial / `0.25 mm` axial stock-to-leave).
   - **Op 2 — 3D Constant-Scallop Finish (`Ø6 mm` Ball):** Bounded by **`[Geometry] -> Cutting Area = Model Silhouette`** (`Tool Center`, with live 3D boundary preview), adapting stepovers between `0.25–1.50 mm` for a uniform `0.04 mm` 3D cusp height.

![Sculpted Mount Bracket (3MF Mesh) — Finished Simulation](../images/samples/mesh-3mf-bracket/hero.png)

![Operation 2 — 3D Constant-Scallop Finish & Model Silhouette Boundary](../images/tutorials/32-parametric-sketching-3mf-svg/03-3mf-bracket-silhouette-sim.png)

---

### Part C — `.svg` Cubic-Bézier Biarc Import (`--sample svg-badge`)

1. Open `chip-gui --sample svg-badge` (or click **`File -> Import 2D Vector (DXF/SVG)...`** and select [`assets/13-badge-logo.svg`](assets/13-badge-logo.svg)).
2. In the **Vector Import** dialog / **Sketch Inspector**:
   - Confirm **`SVG Pixel DPI = 96`** (standard W3C CSS / modern Inkscape; switch to `72` for legacy Adobe Illustrator or `90` for legacy Inkscape `0.91` if needed).
   - Confirm **`Endpoint Join Tolerance = 0.05 mm`** for automatic micro-gap healing.
   - ChipCutter fits every SVG cubic Bézier curve (`C`/`S`/`Q`/`A` commands) into tangent-continuous **`ArcPolyline2D` biarcs** (`kurbo` biarc fitting) and preserves SVG `<g id="...">` groups as selectable **Sub-Layers** (`EMBLEM_POCKET`, `VCARVE_ACCENT`, `OUTLINE`).
3. Inspect the three operations mapped directly to those sub-layers:
   - **Op 1 (`2D Pocket` -> `EMBLEM_POCKET`):** Pockets the annular emblem ring `2.5 mm` deep while automatically nesting and protecting the interior circular counter-island.
   - **Op 2 (`3D V-Carve` -> `VCARVE_ACCENT`):** Carves the flanking SVG accents with a `60°` V-bit using 3D medial-axis corner climbs.
   - **Op 3 (`2D Contour` -> `OUTLINE`):** Cuts the full `8.0 mm` perimeter with `25°` triangular ramped holding tabs — emitting smooth native **`G2`/`G3`** circular arcs along every curved border!

![Pure-2D SVG Badge Sign — Finished Simulation](../images/samples/svg-badge/hero.png)

![Operation 3 — Outer Badge Contour + Tabs & G2/G3 Biarc G-Code Preview](../images/tutorials/32-parametric-sketching-3mf-svg/04-svg-badge-biarcs.png)

---

## 4. Key Parameters & Engineering Takeaways

| Workflow | Critical Parameter | Recommended Value / Behavior |
|---|---|---|
| **Parametric Sketch** | `Rectangle -> Corner Radius` / `Bolt Circle -> BCD, Count` | Stored parametrically and evaluated to exact `f64` lines + circular arcs (never faceted polygons). |
| **TrueType vs. Hershey Text** | `Font Source`: `DejaVu Sans Bold` (Outline) vs. `Hershey` (Single-Line) | Use **Outline** for `2D Pocket` / `3D V-Carve`; use **Hershey** for fast 1-pass `Curve Trace` serial numbers. |
| **`.3mf` Import** | `Mesh Units = Auto` + Watertightness Diagnostic | Reads physical units automatically from the `.3mf` XML manifest; `0` open boundary edges confirms solid watertightness. |
| **`.svg` Import** | `SVG DPI = 96` (Inkscape/W3C) · `72` (Illustrator) | Sets exact physical scaling for unitless `px` SVG coordinates; cubic Béziers convert to `G2`/`G3` biarcs. |
| **Sub-Layer Selection** | `<sketch>:<SUBLAYER>` (e.g. `sk_plate:OUTLINE`) | Maps vector groups cleanly to operations so re-importing or adding entities to a sub-layer updates selections automatically. |

---

## 5. Generate (`Ctrl+G`) & 3D Simulation Verification

1. Press **`Ctrl+G`** on each project (`nameplate`, `mesh-3mf-bracket`, and `svg-badge`).
2. Run **3D Simulation** (`Heightmap` for crisp 2.5D/V-carve speed or **`Tri-Dexel`** with **Smooth Skinned Surfaces** enabled in `Settings -> Simulation` for the sculpted `.3mf` bracket):
   - Confirm **`0 Crashes`** and **`0 Gouges`** across all three workflows.
   - On `nameplate` and `svg-badge`, zoom in on the TrueType **`P`** counter-island, Hershey strokes, and perimeter holding tabs to verify every bridge and serif stays clean and intact.

---

## 6. Post-Processing (`G2`/`G3` Arc Output) & Troubleshooting

1. Open **`[G-Code Preview]`** on `nameplate` and `svg-badge` with **`grbl`** or **`linuxcnc`**:
   - Look for compact **`G2` / `G3` `I` `J`** circular arc moves on both the parametric `R10` filleted plaque corners and the SVG cubic-Bézier biarc curves — drastically reducing controller buffer starvation compared to dense `G1` polyline approximations.

### Troubleshooting

- **"My imported `.svg` came in ~25% too small (or too large)."** — The SVG used unitless `px` coordinates authored at `72 DPI` (Illustrator) instead of `96 DPI` (CSS/Inkscape). Re-import with **`SVG Pixel DPI = 72`** (or `--svg-dpi 72` in the CLI).
- **"My `.3mf` shows open boundary edges in Model Inspector."** — Non-manifold or open-shell meshes can still be surfaced with `Adaptive3D` / `Scallop3D` / `Parallel3D`, but repair inverted normals or holes in your mesh editor if you observe unexpected plunge drops.
- **"A TrueType pocket skipped a narrow stem inside small letters."** — Your flat endmill diameter is wider than the glyph stroke. Reduce the cutter diameter (e.g., `Ø1.5 mm` or `Ø1.0 mm`), increase `Capital Height`, or switch to **3D V-Carve** (`Tutorial 07`) or **Hershey** single-line engraving.

---

## 7. Headless CLI Equivalent (`chipcutter`)

```bash
# 1. Author the parametric Nameplate Pure-2D sketch completely from CLI
chipcutter project new /tmp/nameplate.chip.toml \
  --pure-2d --machine generic --material aluminum-6061-t6 \
  --stock-x 120 --stock-y 60 --stock-z 6 --json
chipcutter sketch create /tmp/nameplate.chip.toml \
  --setup 0 --id sk_plate --name "Nameplate Layout" --plane-ref stock-top --cut-depth 6.0 --json
chipcutter sketch add-rect /tmp/nameplate.chip.toml \
  --sketch sk_plate --id rect_outer --sub-layer OUTLINE --width 110 --height 50 --corner-radius 10 --json
chipcutter sketch add-circle /tmp/nameplate.chip.toml \
  --sketch sk_plate --id circ_gauge --sub-layer WINDOW --x -28 --y 0 --diameter 22 --json
chipcutter sketch add-bolt-circle /tmp/nameplate.chip.toml \
  --sketch sk_plate --id bc_mount --sub-layer HOLES --x -28 --y 0 --bcd 34 --hole-diameter 4.0 --count 6 --json
chipcutter sketch add-text /tmp/nameplate.chip.toml \
  --sketch sk_plate --id txt_logo --sub-layer LOGO --text "CHIP" --font outline --height 14 --x 18 --y 8 --json
chipcutter sketch add-text /tmp/nameplate.chip.toml \
  --sketch sk_plate --id txt_serial --sub-layer SERIAL --text "S/N 2026-08" --font hershey --height 6 --x 18 --y -12 --json
chipcutter sketch inspect /tmp/nameplate.chip.toml --sketch sk_plate --json

# 2. Inspect & import the unit-aware .3mf sculpted bracket
chipcutter generate-sample-step /tmp/08-bracket.3mf --tutorial 08-bracket-3mf
chipcutter inspect /tmp/08-bracket.3mf --json
chipcutter import-mesh /tmp/08-bracket.3mf -o /tmp/bracket_3mf.chip.toml

# 3. Inspect & import the 96 DPI cubic-Bézier .svg badge into a Pure-2D job
chipcutter generate-sample-step /tmp/13-badge-logo.svg --tutorial 13-pure2d-svg
chipcutter inspect /tmp/13-badge-logo.svg --svg-dpi 96 --json
chipcutter import-2d /tmp/13-badge-logo.svg -o /tmp/svg_badge.chip.toml --thickness 8.0 --svg-dpi 96
```

---

## Next Steps

- Continue to [Tutorial 33: Scriptable Headless CLI Project Authoring & CI/Batch Automation](33-scriptable-cli-project-authoring.md) to assemble a full end-to-end project, verify cutting physics & simulation, pack a `.chipz` bundle, and build G-code in one deterministic Bash script.
- Revisit [Tutorial 07: 3D V-Carving, Two-Tool Flat Clearance, & Mated V-Inlays](07-vcarve-inlays.md) and [Tutorial 13: Pure-2D DXF / SVG Vector Import & Portable `.chipz` Bundles](13-pure2d-dxf-svg-workflow.md).
