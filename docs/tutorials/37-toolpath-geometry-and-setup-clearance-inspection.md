[<- Back to Tutorials Index](README.md)

# Tutorial 37: Toolpath Geometry & Setup Clearance Inspection

## 1. Goal & What You'll Learn

Before you even run volumetric material-removal simulation, two fast geometric audits catch the vast majority of CAM programming mistakes:

1. **Toolpath Geometry & Clearance Inspection:** *Did my operation generate uniform axial stepdowns to the exact target floor Z? Is climb milling actually dominating (`> 90%`)? Did engagement-aware feed optimization slow down inside tight corners? What is the exact minimum 3D clearance between the cutting passes/rapids and my toe clamps, keep-out zones, rotary chuck, islands, and walls?*
2. **Setup Layout & Workholding Clearance Inspection:** *Does my machinist vise grip at least `5 mm` of raw stock with safe clearance above the vise base and parallels channel? Are my flip-jig dowel pins symmetric (`0.000 mm` error) and clear of the finished part? When I pattern or nest multiple parts on a sheet, is every part-to-part gap wide enough for the perimeter endmill?*

ChipCutter surfaces both audits natively inside the **Operation Inspector**, **Diagnostics & Log**, **Setup Inspector**, headless `chipcutter`, and MCP (`toolpath_inspect` & `measure(mode="layout_clearances")`).

In this tutorial you will learn how to:

1. **Audit generated operations in the `Toolpath Geometry & Clearance Inspector` card** (Z-levels, stepdowns, stepover & theoretical cusp, entry modes, holding-tab alignment, minimum clearances to fixtures/keep-outs/chucks/islands/walls/necks, climb-vs.-conventional share `%`, and corner feed modulation).
2. **Cross-check Setup-wide toolpath summaries in `Diagnostics & Log`** and reproduce identical metrics via `chipcutter op inspect-toolpath --clearances --json` and MCP `toolpath_inspect`.
3. **Inspect resolved WCS datums, stock border margins, and vise/parallels/clamp/dowel seating** inside the **`Resolved Setup Summary`** and **`Setup Layout & Workholding Clearances`** cards alongside `chipcutter setup inspect` and `chipcutter measure --setup-clearances`.
4. **Verify multi-part rectangular/polar pattern & nested-sheet gap matrices** and snap directly onto stock and fixture bounding boxes in viewport **`Measure` (`M`)** mode.

![Feed-Optimized Adaptive Pocket — Operation Toolpath Geometry & Clearance Inspector Card & Diagnostics Summary](../images/tutorials/t37-01-toolpath-inspector-feed-opt.png)

---

## 2. Prerequisites & Starter Projects

Launch the built-in showcase projects from the Sample Projects Gallery (`File -> Sample Projects Gallery...`) or your terminal:

```bash
# Showcase A — Engagement-Aware Corner Feed Slowdown & Wall Clearances:
chip-gui --sample feed-opt-pocket

# Showcase B — Shared Keep-Out Zones & 3D Toe-Clamp Rapid/Cutting Clearances:
chip-gui --sample keepout-clamps

# Showcase C — Two-Sided Vise + Parallels + Toe-Clamp Seating & Clearances:
chip-gui --sample two-sided-vise

# Showcase D — SMW Modular Fixture Plate, Probed Pin Datum, & Dowel Symmetry:
chip-gui --sample fixture-plate-dowel-flip
```

Companion Sample Gallery pages:
- [Feed-Optimized Adaptive Pocket](../samples/feed-opt-pocket.md)
- [Clamp & Boss Keep-Out Plate](../samples/keepout-clamps.md)
- [Two-Sided Vise & Soft-Jaw Bracket](../samples/two-sided-vise.md)
- [Modular Fixture Plate & Dowel-Pin Flip](../samples/fixture-plate-dowel-flip.md)

---

## 3. Step-by-Step GUI Walkthrough

### Step 1 — Audit Z-Levels, Climb Share, & Feed Slowdowns in `Toolpath Geometry & Clearance Inspector`

1. Launch **`chip-gui --sample feed-opt-pocket`** and press **`Ctrl+G`** to generate both operations.
2. Click **Op 1 (`1. 2D Adaptive Rough (Feed-Optimized)`)** in the left **CAM Browser** and open the **`[Passes]`** (or **`[Linking]`**) tab in the right-hand **Operation Inspector**.
3. Scroll to the **`Toolpath Geometry & Clearance Inspector`** card (expanded automatically on `[Passes]` and `[Linking]`) and verify every section:
   - **`Cutting Bounds (WCS)`:** `X[17.250 mm..82.750 mm] Y[17.250 mm..62.750 mm] Z[-10.000 mm..-5.000 mm]`.
   - **`Rapid / Retract Z`:** `Rapid [5.000 mm..5.000 mm]`.
   - **`Stock Boundary Margin`:** `Min Margin 17.250 mm` (confirming the adaptive cavity stays strictly inside the billet walls).
   - **`Z-Levels & Stepdowns`:** `2 level(s) | dZ 5.000 mm..5.000 mm (uniform)` (`-5.000 mm` and `-10.000 mm`).
   - **`Entry & Linking`:** `helical_ramp` with helical orbit pitch and radius readouts.
   - **`Min Clearances`:** **`Wall XY 17.250 mm`** highlighted in cyan.
   - **`Climb / Conv Share`:** `Climb 93.7% | Conv 6.3%` — verifying high-efficiency climb milling across the adaptive loops.
   - **`Feed Modulation`:** `608 mm/min .. 2048 mm/min (med 1884 mm/min) | Slowdowns: 1466` — proving engagement-aware feed optimization actively throttles down inside tight pocket corners while boosting straight/thin-chip sweeps.
4. Open the bottom **`Diagnostics & Log`** tab to inspect the Setup-wide **`Machinability, Simulation Verification & Toolpath Summary`** table (`OK (0 crit, 0 warn)`, `L/D 4.0x`, `Spindle 17% / 23%`, `Defl 3.7 / 5.1 um`, plus per-op move-type counts, feed range, rapid lifts, and WCS bounds).

---

### Step 2 — Verify Keep-Out & 3D Fixture Clearances on Clamped Jobs

1. Launch **`chip-gui --sample keepout-clamps`** and press **`Ctrl+G`**.
2. Focus **Op 2 (`2. 3D Adaptive Roughing`)** on **`[Passes]`** and scroll to **`Toolpath Geometry & Clearance Inspector`**:
   - Confirm **`Stock Boundary Margin`:** `Min Margin 1.000 mm`.
   - Confirm **`Z-Levels & Stepdowns`:** `2 level(s) | dZ 3.800 mm`.
   - Confirm **`Min Clearances`:** **`Fixture 3D 1.000 mm`** (plus `Rapid-Over-Fix Z` and `Keep-Out XY` clearances whenever keep-outs or rapid-avoidance lifts apply).
   - Confirm **`Climb / Conv Share`:** `Climb 97.4% | Conv 2.6%`.
   - Cross-check the 3D viewport: blue cutting passes stay strictly clear of the coral **Keep-Out Regions** and translucent red **Left / Right Toe Clamps**, while yellow rapid links lift cleanly above the clamp studs.

![Clamp & Boss Keep-Out Plate — Toolpath Geometry & Clearance Inspector Showing Fixture 3D Clearance & Verified Crash-Free Simulation](../images/tutorials/t37-02-toolpath-clearances-keepout-fixtures.png)

---

### Step 3 — Inspect Resolved WCS & Workholding Seating (`Resolved Setup Summary` & `Setup Layout & Workholding Clearances`)

1. Launch **`chip-gui --sample two-sided-vise`** and press **`Ctrl+G`**.
2. Click **`Setup 1 — Top Op (G54)`** in the **CAM Browser** and inspect the two Setup metrology cards rendered at the bottom of the **Setup Inspector** (`[WCS & Post]`, `[Fixtures]`, or `[Heights]`):
   - **`Resolved Setup Summary`** *(expanded by default on `[WCS & Post]`)*: Displays exact **`WCS / Post`**, **`WCS Origin (World)`**, **`WCS Axes (X / Y / Z)`**, **`Stock Kind / Size`**, **`Stock AABB (WCS)`**, **`Model Size / AABB (WCS)`**, **`Clearance / Retract Z`** (`Clear 10.000 mm | Retract 5.000 mm`), **`Items`** counts, and—when applicable—**`Rotary Envelope`** and **`Probed Pin Datum`** offsets.
   - **`Setup Layout & Workholding Clearances`** *(expanded by default on `[WCS & Post]` and `[Fixtures]`)*: Displays:
     - **`Placed Instances`** and **`Stock Borders (X / Y / Z)`** (`Min XY Border Margin`),
     - **`Vise Jaw Seating`** (`Grip` engagement height, `Base Z Clr`, jaw `Opening`, and built-in parallels `Channel` width),
     - **`Parallels Channel & Elevation`** (`Open Channel`, `Thru Clr`, `Stock Bot Z`, `Bed Z`),
     - **`Clamp Spans & Top Z`** (`Span`, `Overhang`, `Top Z` for every toe/strap clamp),
     - plus **`V-Block Seating`**, **`1-2-3 Setup Blocks`**, and **`Flip-Jig / Fixture Plate Dowels`** (`Symmetry Err` & `Min Dowel-Part Clr`) whenever those fixtures are enabled!

![Two-Sided Vise & Soft-Jaw Bracket — Setup Inspector with Safe Z Planes, Resolved Setup Summary, and Setup Layout & Workholding Clearances Cards](../images/tutorials/t37-03-setup-vise-parallels-clearances.png)

---

### Step 4 — Audit Patterned / Nested Part-to-Part Gap Matrices & Snap Fixtures in `Measure` Mode

1. Open any multi-part, patterned, or nested Setup (for example `--sample batch-rectangular-array`, `--sample sheet-nesting-shared-tabs`, or a `2×2` rectangular array created via `Setup Inspector -> [WCS & Post] -> Setup Parts & Placement` or `chipcutter setup pattern-parts`).
2. Inspect **`Setup Layout & Workholding Clearances`**:
   - **`Min Part-to-Part Gap`** displays a green badge when parts clear cleanly (and switches to amber warning if spacing drops below `0.05 mm`).
   - **`Part-to-Part Gap Matrix`** lists exact `XY Gap` and `3D Gap` for every adjacent instance pair (`part_a <-> part_b`), and **`Instance Poses`** lists each copy's exact WCS center, size, Euler rotation, and mirror flags (`[Mirror X]` / `[Mirror Y]`).
3. Press **`M`** in the 3D viewport while **`Fixtures`** and **`Stock`** are visible:
   - In addition to B-Rep faces, edges, bores, and sketches, **`Measure` (`M`)** snaps directly onto **enabled fixture AABB corners/faces** and **Setup stock box corners/faces**, so you can verify jaw-to-feature or clamp-to-stock distances interactively with a cyan 3D dimension leader!

![2x2 Patterned Setup Layout — 4 Placed Part Instances with Machinist Vise & Setup Parts Placement Readout](../images/tutorials/t37-04-patterned-layout-gap-matrix.png)

---

## 4. Key Parameters & Engineering Takeaways

| Inspection Metric | Typical Shop-Floor Target | Why It Matters |
|---|---|---|
| **`Z-Levels & Stepdowns` (`uniform`)** | Even stepdowns `<= 1.0–1.5 × D` (roughing) or `<= 0.5 × D` (slotting) | Catches accidental thin sliver passes or overly deep final cuts before posting G-code. |
| **`Stepover & Cusp`** | Theoretical cusp `<= 0.01–0.03 mm` (3D finishing) | Confirms `Parallel3D` / `Scallop3D` stepover achieves target surface finish without wasting cycle time. |
| **`Climb / Conv Share`** | `>= 85%` climb on rigid CNC mills | High conventional share on aluminum increases rubbing, heat, and burr formation. |
| **`Feed Modulation` (`Slowdowns`)** | Non-zero slowdowns on sharp-corner pockets | Verifies corner radial engagement spikes are throttled automatically so tools do not chatter or snap. |
| **`Min Clearances` (`Fixture 3D`, `Keep-Out XY`, `Chuck`)** | `>= 1.0 mm` radial / `>= 4.0 mm` past rotary chuck jaws | Confirms physical margin around clamps, vises, keep-out zones, islands, and relieved cutter necks before simulation. |
| **`Vise Jaw Seating` (`Grip` & `Channel`)** | `Grip >= 4.0 mm`; `Open Channel > through-cut XY width` | Guarantees safe clamping hold while verifying drills/contours will not cut into parallels or vise ways. |
| **`Min Part-to-Part Gap`** | `>= tool_d + 2.0 mm` (or exact shared-tab gap) | Prevents perimeter contouring on Instance A from slicing into Instance B on nested/patterned sheets. |
| **`Flip-Jig Dowels` (`Symmetry Err`)** | `0.000 mm` symmetry error, `Min Dowel-Part Clr >= 5.0 mm` | Ensures `180°` Op-2 flip registration repeats cleanly without the perimeter cutter clipping dowel pins. |

---

## 5. Generate (`Ctrl+G`), Verification, & MCP Automation

AI agents and automated CI pipelines can query the exact same canonical `ToolpathInspectionReport`, `SetupInspectionReport`, and `SetupClearanceReport` structures via MCP (`chipcutter mcp` or `chip-gui --mcp-port 7843`):

```json
// 1. Generate toolpaths across the active project:
{ "tool": "generate", "arguments": {} }

// 2. Audit an operation's Z-levels, climb share, feed modulation, & clearances:
{
  "tool": "toolpath_inspect",
  "arguments": {
    "setup": "0",
    "op": "op_1_adaptive_feed_opt",
    "include_clearances": true
  }
}

// 3. Inspect resolved Setup WCS, stock AABB, rotary envelope, & probed pin datum:
{ "tool": "setup_inspect", "arguments": { "setup": "0" } }

// 4. Audit part-to-part gaps, stock border margins, & vise/parallels/dowel clearances:
{
  "tool": "measure",
  "arguments": {
    "mode": "layout_clearances",
    "setup": "0"
  }
}
```

---

## 6. Post-Processing & Troubleshooting

After confirming clearances in `Toolpath Geometry & Clearance Inspector` and `Setup Layout & Workholding Clearances`, run `Simulate` (`Ctrl+G` -> `Simulate`) to verify `0 Crashes` / `0 Fixture Collisions` (Rule 6), then post-process via `G-Code Preview` or `chipcutter build`.

### Troubleshooting

- **"`op inspect-toolpath --require-generated` fails with `error_code: ungenerated-operation`."** — Without `--require-generated`, `chipcutter op inspect-toolpath` automatically generates toolpaths on demand. Pass `--cl-bundle <path.json>` if inspecting a pre-generated CL-data bundle with `--require-generated`.
- **"`Min Clearances` does not list `Fixture 3D` or `Keep-Out XY` in CLI output."** — Remember to pass **`--clearances`** to `chipcutter op inspect-toolpath` (or `"include_clearances": true` in MCP `toolpath_inspect`) to enable geometric clearance checks against fixtures, keep-out regions, rotary chucks, islands, walls, and relieved cutter necks.
- **"`Setup Layout & Workholding Clearances` shows `Min Part Gap XY: None`."** — Part-to-part gap matrices populate whenever a Setup contains `>= 2` placed instances (multi-model, multi-body, rectangular/polar patterns, or nested sheets). Single-part setups report `Stock Border Margins` and all enabled workholding seating readouts.
- **"My patterned 2×2 parts show `Min XY Border Margin = 0.000 mm`."** — When using `Relative Box` stock with `0 mm` XY side offsets, the stock hugs the outer envelope of the array. Increase `Relative Box` XY allowances (or switch to `Fixed Box` sheet stock) if you need perimeter clamp margin around the outer parts.

---

## 7. Headless CLI Equivalent (`chipcutter`)

Reproduce toolpath geometry & clearance auditing, vise/parallels seating checks, SMW fixture-plate dowel symmetry verification, and patterned multi-instance gap matrices in an isolated sandbox:

```bash
export WORK="$(mktemp -d /tmp/chipcutter_tut37.XXXXXX)"
export CHIPCUTTER_CONFIG_DIR="$WORK/config"
mkdir -p "$CHIPCUTTER_CONFIG_DIR"

# 1. Audit Feed-Optimized Adaptive Pocket (Z-levels, climb share, 1466 feed slowdowns, wall clearance)
chipcutter generate-sample-step "$WORK/feedopt.step" \
  --tutorial 20-feed-opt --project-out "$WORK/feedopt.chip.toml"
chipcutter op inspect-toolpath "$WORK/feedopt.chip.toml" \
  --op 0 --clearances
chipcutter op inspect-toolpath "$WORK/feedopt.chip.toml" \
  --op 0 --clearances --json > "$WORK/toolpath_report.json"

# 2. Add a Machinist Vise + Parallels to a pocket job & verify 3D fixture clearance
chipcutter generate-sample-step "$WORK/pocket.step" \
  --tutorial 03-pocket --project-out "$WORK/pocket.chip.toml"
chipcutter workholding add-vise "$WORK/pocket.chip.toml" --parallels
chipcutter op inspect-toolpath "$WORK/pocket.chip.toml" \
  --op 0 --clearances

# 3. Inspect resolved WCS + Vise jaw grip, base clearance, & parallels channel width
chipcutter generate-sample-step "$WORK/plate.step" \
  --tutorial 02-contour --project-out "$WORK/plate.chip.toml"
chipcutter workholding add-vise "$WORK/plate.chip.toml" --parallels
chipcutter setup inspect "$WORK/plate.chip.toml" --setup 0
chipcutter measure "$WORK/plate.chip.toml" --setup-clearances

# 4. Run the Fixture Plate Dowel Flip Wizard & verify 0.0000 mm dowel symmetry + pin datum
chipcutter generate-sample-step "$WORK/flip.step" \
  --tutorial 02-contour --project-out "$WORK/flip.chip.toml"
chipcutter workholding plate-flip-wizard "$WORK/flip.chip.toml"
chipcutter setup inspect "$WORK/flip.chip.toml" --setup 1
chipcutter measure "$WORK/flip.chip.toml" --setup 1 --setup-clearances --json

# 5. Pattern a 2x2 rectangular array (12 mm part-to-part gap) & verify gap matrix
chipcutter generate-sample-step "$WORK/pat.step" \
  --tutorial 01-facing --project-out "$WORK/pat.chip.toml"
chipcutter setup pattern-parts "$WORK/pat.chip.toml" \
  --mode rect --count-x 2 --count-y 2 --spacing-x 112 --spacing-y 92
chipcutter measure "$WORK/pat.chip.toml" --setup-clearances --json
```

---

## Next Steps

- Continue to [Tutorial 38: Sketch Dimension, Cutter Profile Caliper, & Extended CAD Topology Inspection](38-sketch-cutter-and-cad-topology-inspection.md) to inspect 2D sketch regions/islands, axial cutter radius `R(dZ)` & holder clearance, and B-Rep surface topology.
- Revisit [Tutorial 36: Interactive Stock Caliper & Quantitative Simulation Metrology](36-interactive-stock-caliper-and-sim-metrology.md), [Tutorial 19: Two-Sided Flip Workholding, 3D Fixtures, & Auto Soft Jaws](19-workholding-flip-jigs-soft-jaws.md), and [Tutorial 24: Avoid / Keep-Out Regions, Model Bounds, & Indexed 3+1 Auto-Rotate](24-keepout-regions-cutting-boundaries.md).
