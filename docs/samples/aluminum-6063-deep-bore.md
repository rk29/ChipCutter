[<- Back to Sample Projects Gallery](README.md)

# Aluminum 6063-T5 Deep Helical Bore & Bar Trim (`Carvera Air`)

**Category:** Pure-2D & DXF / SVG Vector Jobs · **Machine:** Makera Carvera Air (`carvera-air`) · **Material:** Aluminum 6063-T5 Extrusion (`aluminum-6063-t5`) · **Setups:** 1 (`G54`) · **Operations:** 2

```bash
chip-gui --sample aluminum-6063-deep-bore
```

![Aluminum 6063-T5 Deep Helical Bore & Bar Trim — Zero Critical Advisor Alerts](../images/samples/aluminum-6063-deep-bore/hero.png)

## Overview & What It Demonstrates

This Pure-2D CNC bar-stock job demonstrates ChipCutter's Phase 26 & Phase 33 **Machinability Advisor**, **Global Tool Library preferred tools**, **canonical `material_id` exact preset matching**, **`Auto (Derived)` physics presets**, and **safe deep helical boring** in gummy **Aluminum 6063-T5 Extrusion** (`20 × 20 × 125 mm` bar stock) on the **Makera Carvera Air**:

| # | Operation | Strategy | Cutter & Preset | Safety Features |
|---|---|---|---|---|
| 1 | **Bar-End Perimeter Trim** | `Contour2D` (`0.25 mm` stepdown) | `Ø3.175 × 25 mm` 1FL O-Flute · `carvera_al6063_deep` (**Exact** match) | Low radial/axial engagement tuned for `28 mm` stickout (`L/D = 8.8x`) in 6063-T5 |
| 2 | **Deep `Ø5 × 20 mm` Helical Bore** | `DrillBore` (`HelicalBore`) | `Ø3.175 × 25 mm` 1FL O-Flute · `Auto (Derived)` (`__auto_material__`) | `bore_inner_arc_feed_comp = true`, `bore_chip_clear_depth = 3.0 mm`, `bore_finish_pass = false` (`0` critical alerts) |

- **Zero Critical Machinability Advisor Alerts:** Verified against `analyze_project_machinability` on the Carvera Air (`200 W` spindle) with `0` critical alerts—preventing inner-arc wall chip overload, deep full-depth finish-pass chatter, and chip-welding flute recutting.
- **Exact Canonical Preset + `Auto (Derived)` Side-by-Side:** Op 1 showcases exact `PresetMatchQuality::Exact` matching via canonical `material_id = "aluminum-6063-t5"`, while Op 2 uses `Auto (Derived)` (`__auto_material__`) synthesized live from `(Tool, WorkpieceMaterialProfile, machine_max_rpm)`.

### Progressive Operation Captures

![Op 1 — Bar-End Perimeter Trim (6063-T5 Exact Preset)](../images/samples/aluminum-6063-deep-bore/op_01_bar_trim.png)

![Op 2 — Deep Ø5x20mm Helical Through-Bore (Auto Derived + Inner-Arc Feed Comp)](../images/samples/aluminum-6063-deep-bore/op_02_deep_helical_bore.png)

Related step-by-step guides: [Tutorial 30 (Global Tool Library, 13 Materials, & Auto Derived Presets)](../tutorials/30-global-tool-library-auto-presets.md), [Tutorial 26 (Aluminum 6063-T5 Helical Bore Safety)](../tutorials/26-aluminum-6063-helical-bore-safety.md), [Tutorial 23 (Physics Machinability & Measurement)](../tutorials/23-physics-machinability-measurement.md).

---

## Headless CLI Equivalent

```bash
chipcutter generate-sample-step /tmp/al6063_bore.chip.toml --tutorial aluminum-6063-deep-bore
chipcutter validate /tmp/al6063_bore.chip.toml --json
chipcutter simulate /tmp/al6063_bore.chip.toml --json
chipcutter build /tmp/al6063_bore.chip.toml -o /tmp/al6063_gcode --post grbl
```
