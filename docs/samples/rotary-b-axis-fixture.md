[<- Back to Sample Projects Gallery](README.md)

# 4th-Axis `B`-Axis Rotary Fixture (`Makera Z1`, `Y`-Axis)

**Category:** 4th-Axis Rotary (`B`-Axis) · **Machine:** Makera Z1 (`carvera-z1`) · **Material:** Machinable Wax (`machinable-wax`) · **Setups:** 1 (`G54`) · **Operations:** 5

```bash
chip-gui --sample rotary-b-axis-fixture
```

![4th-Axis B-Axis Rotary Fixture — Makera Z1 4-Jaw Chuck along Y-Axis](../images/samples/rotary-b-axis-fixture/hero.png)

## Overview & What It Demonstrates

This dedicated **`Y`-axis (`B`-axis)** rotary milling showcase demonstrates reorienting an `X`-aligned shaft mesh onto the `Y`-axis via per-Setup `Setup.model_transform`, clamping it inside the built-in **Makera Z1** 4-jaw `RotaryModule` fixture aligned along `YAxis`, and posting clean **`B`-word** 4-axis G-code in **Machinable Wax** (`machinable-wax`):

| # | Operation | Strategy & Mode | Cutter & Preset | Highlights |
|---|---|---|---|---|
| 1 | **B-Axis Spiral Surfacing (Collar & Cam)** | `Rotary2Linear` (`ContinuousSpiral`, `Z+Y+B`) | `Ø3.175 × 18 mm` 2FL Ball · `Auto (Derived)` | Continuous `0.7 mm` spiral surfacing across collar groove, 3-lobe cam, and right journal along `Y ∈ [-5, +36]` |
| 2 | **B-Axis Indexed Flat (`B0°`)** | `Pocket2D` (`Indexed3Plus1`, `B = 0°`) | `Ø3.175 × 18 mm` 1FL O-Flute · `Auto (Derived)` | Cardinal `B0°` wrench flat milled cleanly along `Y ∈ [-25, -6]` clear of the `-Y` chuck jaws |
| 3 | **B-Axis Indexed Flat (`B90°`)** | `Pocket2D` (`Indexed3Plus1`, `B = 90°`) | `Ø3.175 × 18 mm` 1FL O-Flute · `Auto (Derived)` | Cardinal `B90°` wrench flat with automatic radial clearance retract and rotary indexing |
| 4 | **B-Axis Indexed Flat (`B180°`)** | `Pocket2D` (`Indexed3Plus1`, `B = 180°`) | `Ø3.175 × 18 mm` 1FL O-Flute · `Auto (Derived)` | Opposing `B180°` wrench flat completing the first opposing pair |
| 5 | **B-Axis Indexed Flat (`B270°`)** | `Pocket2D` (`Indexed3Plus1`, `B = 270°`) | `Ø3.175 × 18 mm` 1FL O-Flute · `Auto (Derived)` | Final `B270°` wrench flat completing all four sides of the `30 × 30 mm` square drive section |

- **Zero-Copy `Setup.model_transform` Axis Realignment:** Rotates the compact `Ø40 × 80 mm` shaft STL `+90°` around `Z` directly on Setup 1 so its axis aligns with `Y` (`B`-axis) without modifying or duplicating the underlying mesh.
- **Built-In `MakeraZ14thAxis` 4-Jaw Fixture along `YAxis`:** Automatically aligns headstock, 50 mm reversible 4-jaw chuck (`stock_grip_depth = 10 mm`), and tailstock live center along `Y`, verified in volumetric **Tri-Dexel** simulation with **`0` crashes**, **`0` Rule 6 fixture collisions**, **`0.010 mm` max gouge**, **`60.2%` In-Tol (`±0.05 mm`)**, and **`3.95%` total error volume** (nearly all remaining excess is the intentional `-Y` chuck-clamped journal allowance).
- **Native `B`-Word G-Code Emission:** Posts cleanly on both `grblhal_4axis` and `linuxcnc_4axis` emitting verified `B` rotary axis coordinates (`B0`, `B90`, `B180`, `B270`, and continuous spiral `B` words).

### Progressive Operation Captures

![Op 1 — B-Axis Continuous Spiral Surfacing over Collar & Cam](../images/samples/rotary-b-axis-fixture/op_01_b_axis_rough.png)

![Ops 2–5 — B-Axis Indexed 3+1 Cardinal Wrench Flats (B0° / B90° / B180° / B270°)](../images/samples/rotary-b-axis-fixture/op_02_b_axis_indexed.png)

Related step-by-step guides: [Tutorial 29 (Off-Axis 4th-Axis Rotary Machining & Built-In Rotary Fixtures)](../tutorials/29-off-axis-rotary-and-rotary-fixtures.md), [Tutorial 30 (Global Tool Library, 13 Materials, & Auto Derived Presets)](../tutorials/30-global-tool-library-auto-presets.md), [Tutorial 10 (Rotary Wrapping & Surfacing)](../tutorials/10-rotary-wrapping-surfacing.md), [Tutorial 11 (Indexed 3+1 Milling)](../tutorials/11-indexed-3plus1-milling.md).

---

## Headless CLI Equivalent

```bash
chipcutter generate-sample-step /tmp/b_axis_shaft.stl --tutorial rotary-b-axis-fixture --project-out /tmp/b_axis.chip.toml
chipcutter validate /tmp/b_axis.chip.toml --json
chipcutter simulate /tmp/b_axis.chip.toml --engine tri-dexel --json
chipcutter build /tmp/b_axis.chip.toml -o /tmp/b_axis_gcode --post grblhal_4axis
```
