[<- Back to Tutorials Index](README.md)

# Tutorial 38: Sketch Dimension, Cutter Profile Caliper, & Extended CAD Topology Inspection

## 1. Goal & What You'll Learn

Accurate CAM programming starts well before toolpath generation—at the geometry and tooling foundations:

1. **2D Sketch & Imported Vector Inspection:** *Did my imported `.dxf` / `.svg` heal cleanly into closed outer regions with preserved inner islands (like the center counter of `"O"` or a display bezel island)? What are the exact bolt-circle hole centers and inter-entity spacing? On a 3D face-anchored sketch, what exact Setup WCS Z height and normal did it resolve to?*
2. **Cutter Axial `dZ` Profile & Holder Caliper:** *On a `5°` tapered ball-nose cutter (`R0.5 mm` tip) or a `60°` V-engraving bit, what is the exact cutting diameter `Dia(dZ)` at `4.0 mm` or `10.0 mm` depth of cut—and at what axial height `dZ` does the `Ø24.00 mm` ER collet nut start?*
3. **Extended CAD Entity & Surface Topology Inspection:** *Are every face normal outward-pointing and every cylindrical/toroidal periodic seam closed? Which faces form the pocket walls around a clicked floor face, what is a single edge's exact length or vertex-to-vertex span, and how do I push a measured floor Z straight into my operation's Bottom Height with atomic `Ctrl+Z` Undo?*

In this tutorial you will learn how to:

1. **Inspect 2D parametric sketches and DXF/SVG imports in the `Sketch Dimension & Topology Inspector` card**, `chipcutter sketch inspect --measure-pair`, and MCP `sketch_inspect`.
2. **Use the Tool Library's interactive `Axial dZ Profile Caliper`** (`dZ` crosshair slider + `Zone` / `R(dZ)` / `Dia(dZ)` + stepped holder envelope table), `chipcutter tools inspect --at-z`, and MCP `tools_inspect`.
3. **Audit B-Rep & segmented mesh topology in the dedicated `Entity & Surface Topology Inspector`** (`CAD Model & Surface Summary`, `Selected Entity & Surface Topology`, and `Topology Expansion Preview`), `chipcutter inspect --topology --expand`, and MCP `cad_inspect`.
4. **Run expanded single-entity & pair `Measure` (`M`) queries** (`--face`, `--edge`, `--edges`, `--vertex`, `--vertices`, `--sketch-pair`, `--mesh-point`) and transfer measured Z heights via **`Set Op Bottom Z`** with atomic Undo.

![Engraved Industrial Nameplate — 2D Sketch Layer, Bolt Circle, TrueType Text with Islands, & Sketch Inspector](../images/tutorials/t38-01-sketch-dimension-inspector.png)

---

## 2. Prerequisites & Starter Projects

Launch the built-in showcase projects from the Sample Projects Gallery (`File -> Sample Projects Gallery...`) or your terminal:

```bash
# Showcase A — Parametric 2D Sketch (Bolt Circle, Gauge Bore, TrueType & Hershey Text):
chip-gui --sample nameplate

# Showcase B — Multi-Layer Imported DXF (Closed Regions, Inner Island, 4x Mounting Holes):
chip-gui --sample pure-2d

# Showcase C — 60° Engraving V-Bit & Tapered Cutter Profile Caliper:
chip-gui --sample vcarve

# Showcase D — 3D STEP Multi-Feature Bracket (Topology Expansion & Exact-f64 Measure):
chip-gui --sample multi-feature
```

Companion Sample Gallery pages:
- [Engraved Nameplate](../samples/nameplate.md)
- [Pure-2D Router Front Panel (DXF)](../samples/pure-2d.md)
- [V-Carve Sign & Mated Male Inlay](../samples/vcarve.md)
- [Multi-Feature Bracket](../samples/multi-feature.md)

---

## 3. Step-by-Step GUI Walkthrough

### Step 1 — Audit Parametric Sketches & DXF/SVG Layers in `Sketch Dimension & Topology Inspector`

1. Launch **`chip-gui --sample nameplate`** (or **`chip-gui --sample pure-2d`**) and click the sketch layer under **`Sketches`** in the left **CAM Browser** (e.g., **`Nameplate Layout & Text`** or **`Router Front Panel (DXF)`**).
2. Click **`Look At Sketch`** in the top-right header of the **Sketch Inspector** to align the orthographic camera perpendicular to the sketch plane.
3. Scroll to the **`Sketch Dimension & Topology Inspector`** card (expanded automatically at the bottom of the Sketch Inspector) and check every diagnostic:
   - **`2D Bounds`:** Exact evaluated `width × height` and `[min .. max]` XY extents.
   - **`Regions & Islands`:** Closed outer regions and preserved inner islands (on **`Router Front Panel (DXF)`**: `7 closed region(s) | 1 inner island(s)`).
   - **`Chains & Healing`:** Open chain count, auto-healed endpoint gaps (`1 healed gap(s)` on `13-router-panel.dxf`), and circle/hole count (`4 circle(s)`).
   - **`3D WCS Plane`:** Reports `[Setup XY]` or `[Face-Anchored]`, exact resolved `Z` height in Setup WCS, origin `(X, Y, Z)`, and host plane normal `N(nx, ny, nz)`—invaluable when verifying associative face-anchored sketches on 3D STEP solids (`Tutorial 31`).
   - **`Evaluated Entities`:** Lists every entity's index, name, kind, evaluated bounding box, perimeter length `L`, hole `Dia`, bolt-circle radius `BC R` and hole count, plus typography `Text` mode, cap height, and `mirrorX` state (for mirrored male V-inlays).

![Pure-2D Router Front Panel (DXF) — Orthographic Sketch View with Closed Regions, Inner Bezel Island, & 4x Ø6 mm Mounting Holes](../images/tutorials/t38-02-dxf-regions-islands-inspector.png)

---

### Step 2 — Evaluate `R(dZ)` / `Dia(dZ)` & Holder Clearance in the Tool Library `Axial dZ Profile Caliper`

1. Launch **`chip-gui --sample vcarve`** and click **`Tools`** on the top toolbar (or select an operation and open **Global Tool Library**).
2. Select **`T8 — Ø6.000 mm Chamfer / Spot Mill (6mm 60° Carbide Engraving V-Bit)`** (or search `Tapered` to pick **`T28 — 5° R0.5mm (1.0mm Tip) 2FL Tapered Ball Nose (1/8" Shank)`**).
3. Look directly below the isotropic **`2D Cutter Profile Preview`** in the left column of the Tool Library modal:
   - Drag the **`dZ:`** slider (or type an exact millimeter height into the numeric field, e.g. `2.500 mm` on the `60°` V-Bit or `10.000 mm` on the `5°` Tapered Ball Nose).
   - A live cyan horizontal crosshair moves up the 2D cutter silhouette with accent contact-width ticks at `±R(dZ)`.
   - The live pill directly beneath the slider updates instantaneously with the classified **`Zone:`** (`Tip`, `Flute`, `Taper`, `Neck`, `Shank`, or `Holder`) and exact **`R=... | Dia=...`** readout.
4. Expand **`Axial dZ Profile Caliper & Holder Steps`** in the right column to inspect canonical derived diameters (`Tip`, `Cut`, `Upper`), `Taper` / `Included` angles, `Non-Rubbing Reach`, `Relieved Neck` clearance, and the full stepped **`Holder Envelope`** (`Start Z 20.00 mm | Nut Dia 24.00 mm | Body Dia 30.00 mm | 5 step(s)`).

![Tool Library Modal — 2D Cutter Profile Preview with Interactive Axial dZ Caliper Slider & Live Zone / R / Dia Readout](../images/tutorials/t38-03-tool-library-axial-dz-caliper.png)

> [!TIP]
> **Prevent Collet Collisions Before Running 3D Relief Carving:** On `T28` (`5° R0.5mm Tapered Ball Nose`, `15.00 mm` LOC, `20.00 mm` stickout), sliding `dZ` from `0.5 mm` (`Ø1.004 mm [Taper]`) to `10.0 mm` (`Ø2.666 mm [Taper]`) to `20.0 mm` (`Ø24.000 mm [Holder]`) immediately shows both the effective groove width at depth and the exact axial clearance before the ER collet nut enters the cavity.

---

### Step 3 — Inspect Face Normals, Periodic Seams, & Topology Expansion in `Entity & Surface Topology Inspector`

1. Launch **`chip-gui --sample multi-feature`** (which loads `sample_multi_feature_bracket.step`, a `90 × 70 × 20 mm` B-Rep solid with `29` faces, `40` loops, and `72` edges).
2. Click **`sample_multi_feature_bracket.step`** under **`Models`** to view the **Model Inspector** summary, then click **`Inspect Entities`** (or simply click any B-Rep face, cylindrical bore, or edge directly in the 3D viewport) to open the dedicated **`Entity & Surface Topology Inspector`**.
3. Review all three topology cards:
   - **`CAD Model & Surface Summary`:** Displays the green **`Normals Outward OK`** badge (or amber `Normal Inversion Detected` if an imported STEP has flipped faces), unit detection (`MILLIMETRE`), body/face breakdown (`plane`, `cyl`, `cone`, `torus`, `nurbs`), edge/vertex counts (`line`, `arc`, `ellipse`, `nurbs`, welded vertices), coaxial hole count, and—for meshes—watertight/manifold status and signed volume (`cm^3`).
   - **`Selected Entity & Surface Topology`:** For any clicked face, reports `Face #<id> - <surface_kind> (Body #0)`, **`Outward OK`** badge, exact **`Surface Area`**, **`Normal / Axis`** unit vector, **`Inner Hole Loops`** count, **`Periodic Surface`** seam status (`Yes - Seam Closed` on cylinders/cones/tori), and a live Setup-WCS **`WCS Measure:`** summary.
   - **`Topology Expansion Preview`:** Previews the exact **`Coplanar Faces`**, **`Coaxial Hole Faces`**, **`Tangent Chain Edges`**, and **`Pocket Wall Faces`** reachable from the clicked seed face before you even assign a CAM selection.

---

### Step 4 — Use Expanded Single/Pair `Measure` (`M`) & Atomic `Set Op Bottom Z`

1. Press **`M`** in the 3D viewport (while an operation such as **Op 1: `Center Cavity Pocket`** is focused if you want to transfer a measured Z depth).
2. Click any single entity—a **planar face** (reports exact WCS `Z` & area), a **line/arc edge** (length or radius/diameter), a **welded vertex** (exact WCS `(X, Y, Z)`), a **sketch entity**, or a **mesh point**—or click a second entity for pair measurements (`Bore to Bore` pitch & wall thickness, `Parallel Planes` gap, `Angled Planes` dihedral angle, or `Point to Point` `3D`/`XY`/`dX`/`dY`/`dZ`).
3. Click **`Set Op Bottom Z`** in the floating Measurement Card to transfer the measured floor or hole bottom directly into the focused operation's **Bottom Height** via ChipCutter's atomic command pipeline—automatically invalidating any downstream Rest Machining operations and undoable in a single **`Ctrl+Z`** step!

![Multi-Feature STEP Bracket — Model Inspector (`Inspect Entities`) & Exact-f64 Bore-to-Bore Measurement Overlay](../images/tutorials/t38-04-cad-topology-and-measure.png)

---

## 4. Key Parameters & Engineering Takeaways

| Inspection Tool | GUI Entry Point | CLI / MCP Equivalent | Real Shop-Floor Check |
|---|---|---|---|
| **Sketch Dimension Inspector** | Sketch Inspector -> `Sketch Dimension & Topology Inspector` | `chipcutter sketch inspect --measure-pair a,b` / MCP `sketch_inspect` | Confirms DXF/SVG scale, healed gaps, letter counter-islands, bolt-circle hole centers, and face-anchored 3D WCS plane `Z`. |
| **Axial `dZ` Profile Caliper** | Tool Library -> `2D Cutter Profile Preview` (`dZ:` slider) & `Axial dZ Profile Caliper & Holder Steps` | `chipcutter tools inspect <tool> --at-z <dz>` / MCP `tools_inspect` | Evaluates exact `R(dZ)` / `Dia(dZ)` along tapers, ball tips, relieved necks, shanks, and ER collet nut steps (`negative-axial-height` guarded). |
| **Entity & Surface Topology Inspector** | Model Inspector -> `Inspect Entities` (or viewport click) | `chipcutter inspect <file> --topology --expand <mode>:<face_id>` / MCP `cad_inspect` | Verifies outward normals, closed periodic seams, inner hole loops, watertight mesh volume, and `coplanar` / `coaxial_holes` / `pocket_walls` / `tangent_chain` expansions. |
| **Expanded CAD `Measure`** | Viewport `Measure` (`M`) + `Set Op Bottom Z` | `chipcutter measure <target> --face/--edge/--edges/--vertex/--vertices/--sketch-pair/--mesh-point` / MCP `measure` | Measures any single or paired CAD/sketch/mesh entity in exact `f64` Setup WCS and transfers bottom Z atomically with Undo. |

---

## 5. Verification & MCP Automation

Every inspection tool in this tutorial routes through the exact same `ProjectSession::query` engine over MCP (`chipcutter mcp` or `chip-gui --mcp-port 7843`):

```json
// 1. Inspect a 2D Sketch Layer and measure center-to-center & edge-to-edge distance between entities 0 and 1:
{
  "tool": "sketch_inspect",
  "arguments": {
    "sketch": "sketch_panel",
    "measure_pair": [0, 1]
  }
}

// 2. Evaluate R(dZ), Dia(dZ), and ProfileZone at 5 axial heights on a 5° Tapered Ball Nose cutter:
{
  "tool": "tools_inspect",
  "arguments": {
    "tool": "carvera_t28_5deg_r05_tapered_ball",
    "scope": "global",
    "probe_dz_mm": [0.0, 0.5, 4.0, 10.0, 20.0]
  }
}

// 3. Inspect STEP B-Rep surface topology and preview pocket walls around floor face #18:
{
  "tool": "cad_inspect",
  "arguments": {
    "include_topology": true,
    "expand_face": 18
  }
}

// 4. Measure a single planar face, a single edge, a vertex pair, or a sketch entity pair:
{ "tool": "measure", "arguments": { "mode": "face", "face_a": 0 } }
{ "tool": "measure", "arguments": { "mode": "edge", "edge_a": 0 } }
{ "tool": "measure", "arguments": { "mode": "vertices", "vertex_a": 0, "vertex_b": 1 } }
{ "tool": "measure", "arguments": { "mode": "sketch_pair", "sketch_a": "sketch_panel", "entity_a": 0, "entity_b": 1 } }
```

---

## 6. Post-Processing & Troubleshooting

Once your sketches, cutter taper/holder clearances, and CAD topology are verified, generate toolpaths (`Ctrl+G`), audit them with [Tutorial 37](37-toolpath-geometry-and-setup-clearance-inspection.md), simulate with [Tutorial 36](36-interactive-stock-caliper-and-sim-metrology.md), and post-process verified G-code.

### Troubleshooting

- **"`tools inspect --at-z -1.0` returns `error_code: negative-axial-height`."** — Axial height `dZ` is measured upward (`+Z`) from the cutter tip (`dZ = 0.0 mm`). Negative values below the cutter tip are rejected explicitly with a clean error banner in the Tool Library and exit code `1` in the CLI.
- **"`sketch inspect --measure-pair` reports `entity-not-found`."** — Entity indices in `--measure-pair <a,b>` are 0-based (or use exact entity IDs such as `circle_1,circle_2`). Run `chipcutter sketch inspect <project> --sketch <id>` first to list entity indices and IDs.
- **"The `Set Op Bottom Z` button does not appear in the Measurement Card."** — Focus an Operation in the left **CAM Browser** before pressing `M` (when a Model or Setup is focused instead of an Operation, only `Copy` and `Clear` appear).
- **"Why does `inspect --topology` show `periodic:closed` on cylindrical faces?"** — Analytic cylinders, cones, and tori wrap `360°` around an axis; `periodic:closed` confirms the B-Rep seam edge is watertight with no split gap that could disrupt drilling, boring, or contour silhouette extraction.

---

## 7. Headless CLI Equivalent (`chipcutter`)

Run all three inspection tools (`sketch inspect`, `tools inspect --at-z`, `inspect --topology --expand`, and extended `measure`) in an isolated sandbox:

```bash
export WORK="$(mktemp -d /tmp/chipcutter_tut38.XXXXXX)"
export CHIPCUTTER_CONFIG_DIR="$WORK/config"
mkdir -p "$CHIPCUTTER_CONFIG_DIR"

# 1. Inspect the multi-layer DXF Router Panel sketch (7 regions, 1 island, 4 holes, 136 mm center pitch)
chipcutter generate-sample-step "$WORK/panel.dxf" \
  --tutorial 13-pure2d-dxf --project-out "$WORK/panel.chip.toml"
chipcutter sketch inspect "$WORK/panel.chip.toml" \
  --sketch 0 --measure-pair 0,1
chipcutter measure "$WORK/panel.chip.toml" \
  --sketch-pair sketch_panel:circle_1,circle_2 --json

# 2. Evaluate axial R(dZ), Dia(dZ), ProfileZone, & holder steps on Tapered Ball Nose & 60° V-Bit
chipcutter tools inspect carvera_t28_5deg_r05_tapered_ball \
  --at-z 0.0 --at-z 0.5 --at-z 4.0 --at-z 10.0 --at-z 20.0 --at-z 35.0
chipcutter tools inspect t8_6mm_60deg_vbit \
  --at-z 0.0 --at-z 1.0 --at-z 2.5 --at-z 5.0 --at-z 15.0 --at-z 35.0 --json

# 3. Inspect 3D STEP surface topology, outward normals, periodic seams, & pocket-wall expansion
chipcutter generate-sample-step "$WORK/bracket.step" --multi-feature
chipcutter inspect "$WORK/bracket.step" --topology --expand pocket_walls:18
chipcutter inspect "$WORK/bracket.step" --topology --expand pocket_walls:18 --json > "$WORK/topo.json"

# 4. Run expanded exact-f64 single & pair CAD measurements
chipcutter measure "$WORK/bracket.step" --face 0
chipcutter measure "$WORK/bracket.step" --edge 0
chipcutter measure "$WORK/bracket.step" --vertices 0,1
chipcutter measure "$WORK/bracket.step" --bores 7,9
chipcutter measure "$WORK/bracket.step" --faces 0,28
chipcutter measure "$WORK/bracket.step" --mesh-point 10.0,-5.0,2.5 --json
```

---

## Next Steps

- Revisit [Tutorial 36: Interactive Stock Caliper & Quantitative Simulation Metrology](36-interactive-stock-caliper-and-sim-metrology.md) and [Tutorial 37: Toolpath Geometry & Setup Clearance Inspection](37-toolpath-geometry-and-setup-clearance-inspection.md) to complete the full end-to-end Phase 54 inspection workflow.
- Explore [Tutorial 25: In-Viewport Click-to-Measure (`M`) & Minimum-Radius / Reach Heatmap](25-in-viewport-measure-reach-heatmap.md), [Tutorial 32: Parametric 2D Sketching, Unit-Aware `.3mf` Meshes, & Cubic-Bézier `.svg` Import](32-parametric-sketching-3mf-svg.md), and [Tutorial 35: Direct 2.5D Machining on STL & Triangle Meshes](35-stl-mesh-25d-machining.md).
