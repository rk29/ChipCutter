[<- Back to Sample Projects Gallery](README.md)

# Eccentric Crankshaft & 4th-Axis Rotary Fixture (`Carvera Air`)

**Category:** 4th-Axis Rotary (`A`-Axis) · **Machine:** Makera Carvera Air · **Material:** Epoxy / Tooling Board (`epoxy-tooling-board`) · **Setups:** 1 (`G54`) · **Operations:** 2

```bash
chip-gui --sample rotary-crankshaft-fixture
```

![Eccentric Crankshaft & 4th-Axis Rotary Fixture — Carvera Air 4-Jaw Chuck & Tailstock](../images/samples/rotary-crankshaft-fixture/hero.png)

## Overview & What It Demonstrates

This off-axis 4th-axis rotary showcase machines a multi-throw eccentric crankshaft (`X ∈ [-26, +26] mm`, `R = 8 mm` main journals, eccentric crank webs up to `R = 18 mm`, and two `180°`-opposed `R = 5 mm` crankpins at `Z = ±9 mm`) from an `80 × 40 × 40 mm` **Epoxy / Tooling Board** square blank on the **Makera Carvera Air**:

| # | Operation | Strategy | Cutter & Preset | Highlights |
|---|---|---|---|---|
| 1 | **Box-Stock Crankshaft Roughing** | `Rotary2Linear` (`ContinuousSpiral`) | `Ø3.175 × 24 mm` 1FL O-Flute · `Auto (Derived)` | Starts at circumscribed box corner radius (`R = 28.28 mm`), stock-aware multi-depth `2.0 mm` stepdown |
| 2 | **Off-Axis Crankshaft Finishing** | `Rotary4AxisSim` (`SimultaneousSpiral`, `SurfaceNormalAutoTilt`) | `Ø3.175 × 24 mm` 2FL Ball · `Auto (Derived)` | Off-axis void-probing finishing across centerline throw pockets (`r_min = 0 mm`) with `0` gouges |

- **Per-Axis `FixedBox` Stock Alignment & Holding Stub:** Uses `FixedBoxXyAlign::PerAxis` (`X = OffsetFromMin(14 mm)`, `Y = Center`) with `CenterZ`, positioning the `80 × 40 × 40 mm` blank across `X ∈ [-40, +40]` so `X ∈ [-40, -26]` forms a clean `14 mm` `-X` chuck stub and `X ∈ [+26, +40]` clears the tailstock live center.
- **Built-In `CarveraAir4thAxis` 4-Jaw `RotaryModule` Fixture:** Clamps the `-X` stub with `stock_grip_depth = 10.0 mm` auto-opening reversible 4-jaw chuck + tailstock and `auto_avoid_fixtures_on_rapids = true`, verified with `0` Rule 6 `FixtureCollision` issues.
- **Per-Setup `Setup.model_transform` Clocking & Tri-Dexel Metrology:** Clocks the crankshaft `15°` around `X` directly on the Setup without mutating the source STL, and runs volumetric `Tri-Dexel` verification separating part-window accuracy from the intact `-X` holding stub.

### Progressive Operation Captures

![Op 1 — Box-Stock Circumscribed StockTop Multi-Depth Roughing](../images/samples/rotary-crankshaft-fixture/op_01_box_rough.png)

![Op 2 — Off-Axis Void-Probing 4-Axis Ball-Nose Finishing](../images/samples/rotary-crankshaft-fixture/op_02_offaxis_finish.png)

Related step-by-step guides: [Tutorial 29 (Off-Axis 4th-Axis Rotary Machining & Built-In Rotary Fixtures)](../tutorials/29-off-axis-rotary-and-rotary-fixtures.md), [Tutorial 30 (Global Tool Library, 13 Materials, & Auto Derived Presets)](../tutorials/30-global-tool-library-auto-presets.md), [Tutorial 12 (Simultaneous 4-Axis Milling)](../tutorials/12-simultaneous-4axis-milling.md), [Tutorial 17 (Tri-Dexel Simulation & Error Metrics)](../tutorials/17-tridexel-simulation-error-metrics.md).

---

## Headless CLI Equivalent

```bash
chipcutter generate-sample-step /tmp/crankshaft.stl --tutorial rotary-crankshaft-fixture --project-out /tmp/crankshaft.chip.toml
chipcutter validate /tmp/crankshaft.chip.toml --json
chipcutter simulate /tmp/crankshaft.chip.toml --engine tri-dexel --json
chipcutter build /tmp/crankshaft.chip.toml -o /tmp/crankshaft_gcode --post grblhal_4axis
```
