[<- Back to Sample Projects Gallery](README.md)

# Nested Plywood Gusset & Rib Sheet (Shared Holding Tabs)

**Category:** 3D STEP Solids · **Material:** Hardwood / Baltic Birch Plywood (`hardwood-plywood`) · **Setups:** 1 (`G54`) · **Operations:** 3

```bash
chip-gui --sample sheet-nesting-shared-tabs
```

![Nested Plywood Gusset & Rib Sheet — 2D True-Shape Nesting & Shared Holding Tabs](../images/samples/sheet-nesting-shared-tabs/hero.png)

## Overview & What It Demonstrates

This multi-part sheet-goods showcase combines two asymmetric 12 mm Baltic Birch STEP parts—an **L-gusset** (`96 × 76 × 12 mm` with lightening pocket & mounting holes) and a **tapered rib/spacer** (`56 × 26 × 12 mm` with mounting holes)—nested onto a synchronized **`220 × 106 × 12 mm`** plywood sheet with **`GrainParallel0Or180`** (`0° / 180°`) grain lock (`2×` gussets + `3×` ribs = `5` placed parts, **`52.6%`** true-shape utilization, `0` overflow):

| # | Operation | Strategy | Cutter & Preset | Highlights |
|---|---|---|---|---|
| 1 | **10x Ø6mm Mounting Holes (All Nested Parts)** | `DrillBore` | `Ø6.0 mm` 118° Stub Drill · `Auto (Derived)` | Part-local hole bindings expand automatically across both nested gussets (`4` holes) and all three tapered ribs (`6` holes) |
| 2 | **Gusset Lightening Pockets (2x)** | `Pocket2D` | `Ø6.0 mm` 3FL Flat Endmill · `Baltic Birch Plywood` | Clears the `6 mm` deep rectangular lightening pockets on both `0°` and `180°`-interlocked L-gussets |
| 3 | **Outer Silhouettes + Shared Holding Tabs** | `Contour2D` (`PartOuterSilhouettes`) | `Ø6.0 mm` 3FL Flat Endmill · `Baltic Birch Plywood` | `7.0 mm` inter-part channel spacing emits **`7` cyan shared holding-tab bridges** spanning neighboring parts plus outer perimeter tabs—verified intact in `chip-sim` |

- **True-Shape Interlocking Nesting (`nest_setup_sheet`):** The two L-gussets interlock head-to-tail at `0°` and `180°`, while the three tapered ribs pack nose-to-tail alongside them under `GrainParallel0Or180` grain constraints (`sync_stock = true`).
- **Shared Holding Bridges (`shared_tabs = true`):** Adjacent contours within `shared_tab_max_gap_mm` automatically merge opposing tabs into synchronized cyan bridge tabs while rotating entry seams onto exterior open walls.

### Progressive Operation Captures

![Op 1 — 10x Mounting Holes Across All 5 Nested Parts](../images/samples/sheet-nesting-shared-tabs/op_01_drill_holes.png)

![Op 2 — 2x L-Gusset Lightening Pockets](../images/samples/sheet-nesting-shared-tabs/op_02_gusset_pockets.png)

![Op 3 — Outer Silhouettes with Shared Holding Bridges](../images/samples/sheet-nesting-shared-tabs/op_03_nested_contour.png)

---

## Headless CLI Equivalent

```bash
chipcutter generate-sample-step /tmp/sheet_l_gusset.step --tutorial sheet-nesting-shared-tabs --project-out /tmp/nested_sheet.chip.toml
chipcutter validate /tmp/nested_sheet.chip.toml --json
chipcutter simulate /tmp/nested_sheet.chip.toml --json
chipcutter build /tmp/nested_sheet.chip.toml -o /tmp/nested_sheet_gcode --post grbl
```
