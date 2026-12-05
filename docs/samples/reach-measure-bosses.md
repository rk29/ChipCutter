[<- Back to Sample Projects Gallery](README.md)

# Reach / Measure Block, Boss Clearing & Imported Stop Fixture (`Makera Z1`)

**Category:** 3D STEP Solids · **Machine:** Makera Z1 (`carvera-z1`) · **Material:** Acetal / Delrin (`acetal-delrin`) · **Setups:** 1 (`G54`) · **Operations:** 5

```bash
chip-gui --sample reach-measure-bosses
```

![Reach / Measure Block, Boss Clearing & Imported Stop Fixture — Makera Z1](../images/samples/reach-measure-bosses/hero.png)

## Overview & What It Demonstrates

This `90 × 65 × 22 mm` Acetal / Delrin STEP inspection and machining block combines five high-value workflows in a single ready-to-simulate project on the **Makera Z1**:

| # | Operation | Strategy | Cutter | Highlights |
|---|---|---|---|---|
| 1 | **Clear Outside Top Boss to Stock** | `Pocket2D` (`ClearOutsideSelectedToStock`) | `Ø6.0 mm` 1FL O-Flute | Clears stock outside the `30 × 22 × 6 mm` proud central boss down to the `Z = 16 mm` deck |
| 2 | **Adaptive Rough Left Pocket (`Ø6 mm`)** | `Pocket2D` (`Adaptive`) | `Ø6.0 mm` 1FL O-Flute | Toggle **`Reach / Min-R`** here to see amber/crimson warnings on the `R1.5 mm` corners, `3.5 mm` slot, and `14 mm` deep pocket |
| 3 | **Finish `R1.5` Corners & `3.5 mm` Slot (`Ø3 mm`)** | `Pocket2D` | `Ø3.0 mm` 3FL Flat | Switches to `Ø3 mm` (`R = 1.5 mm`), clearing the tight corners and narrow `3.5 mm` slot cleanly |
| 4 | **Trace Associative Planar-Face Sketch** | `ChamferTrace` (`CurveTrace`) | `Ø3.0 mm` 3FL Flat | Driven by an associative 2D sketch anchored directly to the stepped `Z = 16 mm` STEP face (`SketchAnchor::PlanarFace`) |
| 5 | **Helical Bore Twin `Ø8 / Ø10` Datum Holes** | `DrillBore` (`HelicalBore`) | `Ø3.0 mm` 3FL Flat | Helical bores with `bore_inner_arc_feed_comp = true` at an exact `16.0 mm` pitch for `Measure (M)` checks |

- **Built-In `Measure (M)` & `Reach / Min-R` Geometry:** Press **`M`** to inspect the `16.0 mm` center-to-center bore pitch, wall thicknesses, and `30°` angled front-right reference chamfer face; toggle **`Reach / Min-R`** on Op 2 (`Ø6 mm`) vs. Op 3 (`Ø3 mm`) to see tight-radius and deep-flute reach overlays update live.
- **Preloaded 3D `FixtureKind::ImportedModel` Stop Block:** Bundles a watertight `L`-shaped machined corner stop block (`31-step-stop-fixture.stl`, `ModelRole::Fixture`) positioned cleanly outside the `-X / -Y` stock corner, preloaded automatically in memory in the GUI and exported alongside `--project-out` in the CLI for Rule 6 `FixtureCollision` verification (`0` collisions).

### Progressive Operation Captures

![Op 1 — Clear Outside Top Boss to Stock](../images/samples/reach-measure-bosses/op_01_boss_clear.png)

![Op 2 — Adaptive Rough Left Pocket (Ø6mm — Reach / Min-R Check)](../images/samples/reach-measure-bosses/op_02_rough_reach.png)

![Op 3 — Finish R1.5 Corners & 3.5mm Narrow Slot (Ø3mm)](../images/samples/reach-measure-bosses/op_03_rest_slot.png)

![Op 4 — Trace Associative Planar-Face Sketch on Stepped Deck](../images/samples/reach-measure-bosses/op_04_face_sketch_trace.png)

![Op 5 — Helical Bore Twin Ø8 / Ø10 Datum Holes](../images/samples/reach-measure-bosses/op_05_bores.png)

Related step-by-step guides: [Tutorial 31 (Overhang-Safe Milling, Face-Anchored Sketches, Boss Clearing, & Imported Fixtures)](../tutorials/31-overhang-safe-milling-and-advanced-cad.md), [Tutorial 25 (In-Viewport Measure & Reach Heatmap)](../tutorials/25-in-viewport-measure-reach-heatmap.md), [Tutorial 24 (Keep-Out Regions & Cutting Boundaries)](../tutorials/24-keepout-regions-cutting-boundaries.md).

---

## Headless CLI Equivalent

```bash
chipcutter generate-sample-step /tmp/reach_block.step --tutorial reach-measure-bosses --project-out /tmp/reach_block.chip.toml
chipcutter validate /tmp/reach_block.chip.toml --json
chipcutter simulate /tmp/reach_block.chip.toml --json
chipcutter build /tmp/reach_block.chip.toml -o /tmp/reach_gcode --post grbl
```
