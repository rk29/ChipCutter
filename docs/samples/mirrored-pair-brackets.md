[<- Back to Sample Projects Gallery](README.md)

# Left/Right Mirrored Bracket Pair

**Category:** 3D STEP Solids · **Material:** Aluminum 6061-T6 (`aluminum-6061-t6`) · **Setups:** 1 (`G54`) · **Operations:** 4

```bash
chip-gui --sample mirrored-pair-brackets
```

![Left/Right Mirrored Bracket Pair — YZ Mirror Pattern & Shared Bridge Tab](../images/samples/mirrored-pair-brackets/hero.png)

## Overview & What It Demonstrates

This parametric mirroring showcase takes a single asymmetric handed `64 × 48 × 12 mm` 6061-T6 mounting bracket (`handed_mounting_bracket.step`) and reflects it across the **`YZ` plane (`x = -3.5 mm`)** via `PartPatternSpec::Mirror` (`keep_original = true`), creating an unmistakably opposite-handed Left/Right pair separated by an exact `7.0 mm` vertical spine channel:

| # | Operation | Strategy | Cutter & Preset | Highlights |
|---|---|---|---|---|
| 1 | **Face Plate Top (1.0mm)** | `Facing` | `Ø38.0 mm` 3-Insert Face Mill · `Aluminum 6061` | Faces `1.0 mm` top stock across both L/R brackets in two `0.5 mm` passes |
| 2 | **Lightening Pockets (L/R Pair)** | `Pocket2D` | `Ø6.0 mm` 3FL Flat Endmill · `Aluminum 6061 - Roughing` | Single part-local pocket binding resolves cleanly across both the original and mirrored (`det = -1` right-handed re-oriented) B-Rep solids |
| 3 | **4x Ø6mm Mounting Holes (L/R Pair)** | `DrillBore` | `Ø6.0 mm` 118° Stub Drill · `Aluminum 6061` | Drills all four mounting holes across both handed brackets |
| 4 | **Outer Profiles + Shared Bridge Tabs** | `Contour2D` (`PartOuterSilhouettes`) | `Ø6.0 mm` 3FL Flat Endmill · `Aluminum 6061 - Roughing` | Cuts both handed outer silhouettes with a **shared holding bridge** across the `7.0 mm` central spine channel plus outer perimeter tabs |

### Progressive Operation Captures

![Op 1 — Face Plate Top](../images/samples/mirrored-pair-brackets/op_01_face.png)

![Op 2 — Lightening Pockets on Original & Mirrored Solids](../images/samples/mirrored-pair-brackets/op_02_pockets.png)

![Op 3 — 4x Mounting Holes (L/R Pair)](../images/samples/mirrored-pair-brackets/op_03_drill.png)

![Op 4 — Outer Profiles with Shared Bridge Tab](../images/samples/mirrored-pair-brackets/op_04_contour_shared_tabs.png)

---

## Headless CLI Equivalent

```bash
chipcutter generate-sample-step /tmp/handed_bracket.step --tutorial mirrored-pair-brackets --project-out /tmp/mirrored_pair.chip.toml
chipcutter validate /tmp/mirrored_pair.chip.toml --json
chipcutter simulate /tmp/mirrored_pair.chip.toml --json
chipcutter build /tmp/mirrored_pair.chip.toml -o /tmp/mirrored_pair_gcode --post grbl
```
