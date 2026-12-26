[<- Back to Tutorials Index](README.md)

# Tutorial 36: Interactive Stock Caliper & Quantitative Simulation Metrology

## 1. Goal & What You'll Learn

A green `Verified Crash-Free` badge tells you a program will not crash a rapid or gouge the finished solid—but before clamping expensive billet or fixture stock onto the table, machinists still need hard numbers directly off the **simulated machined stock**: *How many cubic millimeters of metal did this setup actually remove? Did the T-slot cutter clear a full `6.00 mm` undercut cavity under the `8.00 mm` overhanging roof? Did all four holding tabs survive at full bridge height? How wide is a tapered V-carve groove at its top vs. floor, and is a 4th-axis rotary part cleanly separated from its chuck holding stub?*

ChipCutter answers every one of those questions from a single canonical post-simulation metrology & stock-caliper engine shared identically across the desktop GUI (`chip-gui`), headless CLI (`chipcutter`), and MCP automation (`chip-mcp`).

In this tutorial you will learn how to:

1. **Read single-setup Stock Volume & quantitative Error-Volume metrics** (`Initial`, `Removed`, `Remaining` volume in `mm^3` / `%`, plus `In-Tol %`, `RMS`, `MAE`, `P95`, `P99`, `Max Excess`, `Max Gouge`, and `Holding Stub Volume`) in the **`Simulation Timeline`** HUD and `chipcutter simulate --json`.
2. **Switch in-viewport `Measure` mode (`M`) to `Simulated Stock` or `Both`** in the floating **`Measure Source & Stock Caliper`** overlay card to probe post-simulation surface Z height, cut depth, remaining wall thickness, and signed target deviation at any WCS coordinate.
3. **Cast multi-span 3D caliper rays across undercuts** (`Ray` mode) to verify overhanging roofs, buried DIN 650 T-slot cavities, and remaining floor thickness directly on Tri-Dexel volumetric stock.
4. **Audit holding-tab bridges, V-carve groove cross-sections, and rotary axial U-zones** (`Verify Tabs`, `Groove`, `Rotary U`) interactively in the GUI and reproducibly via `chipcutter measure --simulated-stock` and MCP `measure(source="simulated_stock")`.

![Undercut & 3D Deburr Block — Tri-Dexel Volumetric Error Heatmap & Single-Setup Stock Volume HUD](../images/tutorials/t36-01-sim-hud-volumes-metrology.png)

---

## 2. Prerequisites & Starter Projects

Launch any of the built-in showcase projects used in this walkthrough directly from the Sample Projects Gallery (`File -> Sample Projects Gallery...`) or from your terminal:

```bash
# Showcase A — DIN 650 M8 T-Slot, 60° Dovetail, Lollipop Undercut & Tri-Dexel Metrology:
chip-gui --sample undercut-deburr

# Showcase B — Prismatic Multi-Op Block with Holding Tabs & Tri-Dexel Error Heatmap:
chip-gui --sample cam-torture

# Showcase C — Eccentric 4th-Axis Crankshaft with Part-Window vs. Holding-Stub Metrology:
chip-gui --sample rotary-crankshaft-fixture
```

Companion Sample Gallery pages:
- [Undercut & 3D Deburr Block](../samples/undercut-deburr.md)
- [CAM Torture Block](../samples/cam-torture.md)
- [Eccentric Crankshaft & 4th-Axis Rotary Fixture](../samples/rotary-crankshaft-fixture.md)

---

## 3. Step-by-Step GUI Walkthrough

### Step 1 — Read Single-Setup Stock Volume & Quantitative Metrology in the Simulation HUD

1. Launch **`chip-gui --sample undercut-deburr`** and press **`Ctrl+G`** to generate all six operations (`Face Top`, `Pre-Slot Throats`, `M8 T-Slot Undercut`, `60° Dovetail Guideway`, `Lollipop Overhang Undercut`, and `3D Edge Deburr & Back-Chamfer`).
2. Open **`Edit -> Settings... (Ctrl+,) -> Simulation`** (or click the **Simulation engine chip** at the left of the bottom **`Simulation Timeline`** tab) and confirm **`Tri-Dexel (Volumetric 3D)`** is selected—required so overhanging T-slot roofs and dovetail flanks are modeled volumetrically rather than as a 2.5D heightfield.
3. Click **`Simulate`** in the top toolbar and scrub to **`End`** (`100%`).
4. Select **`Stock: Error`** in the **`Simulation Timeline`** bar to display the signed **Error Deviation Heatmap** (`-1.000 mm Gouge` to `+1.000 mm Excess`, `±0.050 mm Tol`).
5. Read both live metrology readouts:
   - **Viewport Error Legend:** `In-Tol: 97.5% | RMS: 0.030 mm` (`Verified Crash-Free`, `0` critical errors, `0` warnings).
   - **Single-Setup Stock Volume HUD Row:** `Stock Volume: Initial 232000.0 mm^3 | Removed 36127.7 mm^3 (15.6%) | Remaining 195872.3 mm^3`.
   - Click **`Export Metrology JSON…`** in the **`Simulation Timeline`** toolbar anytime to save the full per-operation error progression, `P95`/`P99` percentiles, and exact worst-excess / worst-gouge WCS coordinates to disk.

---

### Step 2 — Activate `Measure` Mode (`M`) & Switch to the `Measure Source & Stock Caliper` Card

1. With the completed Tri-Dexel simulation still active, press **`M`** (or click **`Measure`** in the bottom viewport HUD).
2. Notice **two non-overlapping floating cards** inside the 3D viewport:
   - **Bottom-Left CAD Measurement Card:** Exact-`f64` B-Rep measurements (`Parallel Planes`, `Bore to Bore`, `Copy`, `Clear`, and 1-click **`Set Op Bottom Z`**).
   - **Bottom-Right `Measure Source & Stock Caliper` Card:** Displays the **`Source: CAD | Simulated Stock | Both`** selector whenever a simulation result exists for the active Setup.
3. Switch **`Source:`** to **`Simulated Stock`** (or **`Both`** to cross-check exact CAD dimensions side by side with post-simulation machined stock).

![Measure Mode (`M`) Over Tri-Dexel Simulated Stock — CAD Measurement Card & Measure Source & Stock Caliper Overlay](../images/tutorials/t36-02-stock-caliper-overlay.png)

---

### Step 3 — Probe Point Surface Depth & Cast a Multi-Span Vertical Ray Through the T-Slot Undercut

1. In the **`Measure Source & Stock Caliper`** card, select **`Point`**:
   - Click anywhere on the faced top deck (or enter `X=0.000`, `Y=0.000`, `Z=0.000` and click **`Probe`**).
   - Read the live readout: `Stock Hit: Yes (tri_dexel)`, `Surface Z: -1.000 mm`, `Cut Depth: 1.000 mm`, `Remaining Thk: 28.000 mm`, `Target Dev: +0.0000 mm`—confirming the `1.0 mm` top facing pass landed dead-on target.
2. Switch the probe tab to **`Ray`**:
   - Enter **`Orig:`** `X=0.00`, `Y=-26.00`, `Z=-32.00` (beneath the DIN 650 M8 T-slot wing overhang) and **`Dir:`** `X=0.00`, `Y=0.00`, `Z=1.00` (straight upward `+Z`), then click **`Cast Ray`** (or click two 3D endpoints in the viewport to define a custom caliper ray).
   - Inspect the multi-span readout and 3D span gizmo:
     - `Ray Spans: 2 solid span(s), 1 cavity(ies)`
     - `Max Cavity Height: 6.000 mm`
     - `Span #1: 14.000 mm (Z -29.00..-15.00)` — solid floor beneath the T-slot wing
     - `Cavity #1: 6.000 mm (Z -15.00..-9.00)` — exact `6.00 mm` DIN 650 M8 undercut air gap!
     - `Span #2: 8.000 mm (Z -9.00..-1.00)` — solid overhanging T-slot roof up to the faced top deck!

> [!TIP]
> **Why `Tri-Dexel` Matters for Undercut Rays:** A 2.5D heightmap stores only one top Z height per `(X, Y)` column and cannot represent overhangs. Whenever you cast a `Ray` caliper through a T-slot, dovetail, thread groove, or flipped two-sided pocket, always simulate in **`Tri-Dexel (Volumetric 3D)`** so every solid roof, internal cavity, and floor span is resolved accurately.

---

### Step 4 — Verify Holding-Tab Bridges, Tapered Grooves, & Rotary Axial U-Zones

1. **Holding-Tab Bridges (`Verify Tabs`):**
   - Open **`chip-gui --sample cam-torture`** (or any job using `2D Contour` holding tabs), generate (`Ctrl+G`), simulate in **`Tri-Dexel`**, press **`M`**, switch **`Source:`** to **`Simulated Stock`**, choose **`Verify Tabs`**, and click **`Verify All Holding Tabs`**.
   - Confirm the green **`TABS PASS`** badge alongside `intact` count, `Bridge Height` (`min / mean / max`), and `Max Kerf Bottom Clr`.
   - Notice the **`Simulation Timeline`** HUD also reports **`Stock Volume: Initial 200928.0 mm^3 | Removed 68190.7 mm^3 (33.9%) | Remaining 132737.4 mm^3`** with `In-Tol: 97.6% | RMS: 0.100 mm`.

![CAM Torture Block — Tri-Dexel Error Heatmap & Single-Setup Removed/Remaining Stock Volume HUD](../images/tutorials/t36-03-holding-tabs-sim-metrology.png)

2. **Tapered V-Carve & Ball-Nose Groove Widths (`Groove`):**
   - Open **`chip-gui --sample vcarve`**, simulate to `100%`, press **`M`**, switch **`Source:`** to **`Simulated Stock`**, and select **`Groove`**.
   - Click start point **`A`** and end point **`B`** across a carved letter stroke (or enter `A`, `B`, and top reference `Z` manually and click **`Measure Groove`**) to read exact **`Groove Depth`**, **`Top / Bottom Width`**, and **`Z Min / Max`** directly from the cut stock surface.
3. **Rotary Part-Window vs. Holding-Stub Metrology (`Rotary U`):**
   - Open **`chip-gui --sample rotary-crankshaft-fixture`**, simulate in **`Tri-Dexel`** to `100%`, and observe how ChipCutter separates the machined crank journals (`In-Tol: 89.3% | RMS: 0.188 mm`, `Removed 70047.4 mm^3 (54.7%)`) from the intentional chuck & tailstock **holding stubs** (blue zones at the ends).
   - Press **`M`**, switch **`Source:`** to **`Simulated Stock`**, choose **`Rotary U`**, set **`U: min / max`** to bracket an axial feature zone (such as a wrench flat or journal section), and click **`Probe U`** to read `R min / mean / max`, zone `RMS`, `In-Tol %`, and `Gouge`.

![Eccentric Crankshaft & 4th-Axis Rotary Fixture — Tri-Dexel Part-Window Metrology, Holding Stubs, & Stock Volume HUD](../images/tutorials/t36-04-rotary-holding-stub-metrology.png)

---

## 4. Key Parameters & Engineering Takeaways

| Caliper / Metrology Tool | GUI Location / CLI Flag | Engineering Question Answered |
|---|---|---|
| **Single-Setup Stock Volume** | `Simulation Timeline` HUD (`Stock Volume: Initial \| Removed \| Remaining`) / `simulate --json` | Checks exact chip volume removed (`mm^3` & `%`) to estimate chip load, coolant/swarf evacuation, and stock mass reduction. |
| **Quantitative Error Dashboard** | `Simulation Timeline` + `Stock: Error` / `simulate --report <file.json>` | Quantifies `RMS`, `MAE`, `P95`, `P99`, `In-Tol %`, `Max Excess`, `Max Gouge`, and `Holding Stub Volume` rather than eyeballing colors. |
| **`Point` Stock Probe** | `Measure (M)` -> `Source: Simulated Stock` -> `Point` / `measure --simulated-stock --stock-point x,y,z` | Verifies exact remaining floor Z, cut depth from initial top, wall thickness, and signed target deviation (`+` excess / `-` gouge). |
| **`Ray` Multi-Span Caliper** | `Measure (M)` -> `Ray` / `measure --simulated-stock --stock-ray ox,oy,oz,dx,dy,dz` | Pierces overhangs and T-slots/dovetails to measure every solid span length and internal air-cavity height in 3D Tri-Dexel stock. |
| **`Verify Tabs` Caliper** | `Measure (M)` -> `Verify Tabs` / `measure --simulated-stock --verify-tabs` | Confirms every holding tab leaves an intact material bridge above the cut kerf (`TABS PASS` vs. `TABS FAIL`) before parting off. |
| **`Groove` Section Caliper** | `Measure (M)` -> `Groove` / `measure --simulated-stock --groove-section x0,y0,x1,y1,z_ref` | Measures V-bit or ball-nose groove depth plus top-lip vs. floor width across any 2D cross-section line. |
| **`Rotary U` Axial Caliper** | `Measure (M)` -> `Rotary U` / `measure --simulated-stock --rotary-u-zone u_min,u_max` | Samples cylindrical rotary stock over specific axial `U` bands to verify journal diameters, collar steps, and zero jaw-side gouges. |

> [!WARNING]
> **Do Not Confuse Intentional Deburr Chamfers with Accidental Gouges:** On `undercut-deburr`, Op 6 intentionally breaks sharp CAD edges (`Deburr3D`) with a small chamfer (`0.35 mm` max depth along the rim), which appears in raw volumetric `max_gouge_mm` (`0.347 mm`) while keeping `critical_error_count == 0` because ChipCutter's verifier explicitly honors `intentional_edge_break_mm`. Always check `critical_error_count == 0` alongside `In-Tol %` and `per_operation` progression.

---

## 5. Generate (`Ctrl+G`), 3D Simulation Verification, & MCP Automation

Every stock-caliper and metrology query is also available to AI coding/CAM agents over MCP (`chipcutter mcp` or `chip-gui --mcp-port 7843`; see [AI Agents & MCP Guide](../mcp-and-agents.md)). Once `simulate` runs, `McpSessionState` caches the per-setup simulated stock automatically so follow-up `measure(source="simulated_stock", ...)` calls execute instantaneously without re-simulating:

```json
// 1. Run Tri-Dexel simulation and cache post-sim stock on the active Setup:
{ "tool": "simulate", "arguments": { "engine": "tri-dexel", "resolution": "standard" } }

// 2. Query cached metrology again without re-running simulation:
{ "tool": "simulate", "arguments": { "query_only": true } }

// 3. Cast a vertical multi-span caliper ray through the DIN 650 M8 T-slot wing:
{
  "tool": "measure",
  "arguments": {
    "source": "simulated_stock",
    "probe_kind": "ray",
    "origin_wcs": [0.0, -26.0, -32.0],
    "dir_wcs": [0.0, 0.0, 1.0]
  }
}

// 4. Verify all holding tabs on a contoured plate:
{ "tool": "measure", "arguments": { "source": "simulated_stock", "probe_kind": "verify_tabs" } }

// 5. Measure a V-carve groove cross-section or rotary axial U-zone:
{
  "tool": "measure",
  "arguments": {
    "source": "simulated_stock",
    "probe_kind": "groove_section",
    "start_xy_wcs": [-55.0, 0.0],
    "end_xy_wcs": [55.0, 0.0],
    "z_ref_wcs": 0.0
  }
}
```

---

## 6. Post-Processing & Troubleshooting

Once `simulate --engine tri-dexel` confirms `0` critical errors and your stock-caliper probes confirm critical cavity heights, remaining wall thicknesses, and intact holding tabs, export verified G-code via **`Post`** / **`G-Code Preview`** or `chipcutter build`.

### Troubleshooting

- **"The `Simulated Stock` and `Both` buttons in the Stock Caliper card are disabled."** — Run **`Simulate`** for the active Setup first. Switching Setups or editing an operation invalidates stale stock caches; re-run `Simulate` (or in CLI omit `--require-existing-sim` to simulate on demand).
- **"`measure --simulated-stock --stock-point` returned `hit: false`."** — Confirm your query coordinates are in **Setup WCS** (not CAD world coordinates). Run `chipcutter setup inspect <project>` first to check `Stock AABB (WCS)`—for example, `undercut-deburr` uses `Stock Top Center` (`X:[-50..50]`, `Y:[-40..40]`, `Z:[-29..0]`), whereas `02-contour` uses `Stock Top Front-Left`.
- **"My vertical ray through a T-slot only returned `1` solid span instead of `2` spans + `1` cavity."** — Two common causes: (1) you simulated in `Heightmap` instead of `--engine tri-dexel`, or (2) your ray `(X, Y)` passed down the open center throat instead of under the overhanging wing (`Y = -26` or `Y = -14` on `undercut-deburr`).
- **"CLI `measure --simulated-stock` returned `error_code: zero-length-ray` or `invalid-probe-geometry`."** — A caliper ray requires a non-zero direction vector `(dx, dy, dz)` and a groove section line must intersect the simulated stock XY footprint.

---

## 7. Headless CLI Equivalent (`chipcutter`)

Run all five post-simulation stock caliper probes (`--stock-point`, `--stock-ray`, `--verify-tabs`, `--groove-section`, and `--rotary-u-zone`) plus full Tri-Dexel metrology in an isolated sandbox:

```bash
export WORK="$(mktemp -d /tmp/chipcutter_tut36.XXXXXX)"
export CHIPCUTTER_CONFIG_DIR="$WORK/config"
mkdir -p "$CHIPCUTTER_CONFIG_DIR"

# 1. Generate the Undercut & 3D Deburr Block project and run Tri-Dexel metrology
chipcutter generate-sample-step "$WORK/undercut.step" \
  --undercut-block --project-out "$WORK/undercut.chip.toml"
chipcutter setup inspect "$WORK/undercut.chip.toml"
chipcutter simulate "$WORK/undercut.chip.toml" --engine tri-dexel \
  --report "$WORK/undercut_sim.json" --json

# 2. Probe top-deck surface height & target deviation at WCS (0, 0, 0)
chipcutter measure "$WORK/undercut.chip.toml" --simulated-stock \
  --engine tri-dexel --stock-point 0,0,0 --json

# 3. Cast a vertical +Z caliper ray across the M8 T-slot wing (floor + 6 mm cavity + 8 mm roof)
chipcutter measure "$WORK/undercut.chip.toml" --simulated-stock \
  --engine tri-dexel --stock-ray 0,-26,-32,0,0,1 --json

# 4. Verify all 4 holding-tab bridges on the Tutorial 02 Contour Plate (min bridge = 1.600 mm)
chipcutter generate-sample-step "$WORK/contour.step" \
  --tutorial 02-contour --project-out "$WORK/contour.chip.toml"
chipcutter measure "$WORK/contour.chip.toml" --simulated-stock \
  --verify-tabs --json

# 5. Measure a V-carve groove cross-section across the Tutorial 07 Medial V-Carve plaque
chipcutter generate-sample-step "$WORK/vcarve.step" \
  --tutorial 07-vcarve-medial --project-out "$WORK/vcarve.chip.toml"
chipcutter measure "$WORK/vcarve.chip.toml" --simulated-stock \
  --groove-section -55,0,55,0,0 --json

# 6. Inspect rotary cylindrical surface radius & target deviation across axial U=[5..75] mm
chipcutter generate-sample-step "$WORK/rotary.stl" \
  --tutorial 10-rotary-axial --project-out "$WORK/rotary.chip.toml"
chipcutter measure "$WORK/rotary.chip.toml" --simulated-stock \
  --rotary-u-zone 5,75 --tolerance 0.15 --json
```

---

## Next Steps

- Continue to [Tutorial 37: Toolpath Geometry & Setup Clearance Inspection](37-toolpath-geometry-and-setup-clearance-inspection.md) to audit Z-levels, stepdowns, cusp height, climb/conventional share, feed slowdowns, keep-out/fixture clearances, and multi-part layout gap matrices before running simulation.
- Revisit [Tutorial 17: Tri-Dexel Volumetric Simulation & Quantitative Error-Volume Analysis](17-tridexel-simulation-error-metrics.md) and [Tutorial 22: Undercut Milling: Keyways, T-Slots, Dovetails, & Lollipop 3D Undercuts](22-undercut-tslot-dovetail-lollipop.md).
- Browse the complete [CLI Reference](../cli-reference.md) and [AI Agents & MCP Guide](../mcp-and-agents.md).
