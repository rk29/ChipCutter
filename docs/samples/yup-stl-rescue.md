[<- Back to Sample Projects Gallery](README.md)

# Y-Up STL Orientation & `1.5×` Scale Rescue

**Category:** 3D Meshes (`STL` / `OBJ` / `3MF`) · **Material:** Aluminum 6061-T6 (`aluminum-6061-t6`) · **Setups:** 1 (`G54`) · **Operations:** 2

```bash
chip-gui --sample yup-stl-rescue
```

![Y-Up STL Orientation & 1.5x Scale Rescue — Phase 34 Split](../images/samples/yup-stl-rescue/hero.png)

## Overview & What It Demonstrates

This one-click mesh rescue sample promotes the Y-Up off-origin bracket STL (`16-yup-bracket.stl`) into the Sample Projects Gallery to demonstrate Phase 34's clean separation between **project-level uniform scaling** and **per-setup rigid model placement**:

| # | Operation | Strategy | Cutter & Preset | Highlights |
|---|---|---|---|---|
| 1 | **3D Adaptive Roughing** | `Adaptive3D` | `Ø6.0 mm` Flat Endmill · `Auto (Derived)` | High-speed 3D roughing leaving `0.30 mm` radial / `0.25 mm` axial stock on the scaled Z-Up boss |
| 2 | **3D Parallel Surface Finish** | `Parallel3D` (`45°` raster) | `Ø6.0 mm` Ball Endmill · `Auto (Derived)` | Smooth `1.2 mm` stepover finishing over the rescued sculpted boss and pedestal |

- **Project-Level Scale on `ModelEntry.transform`:** Holds strictly the uniform `1.5×` physical scale (`scale = [1.5, 1.5, 1.5]`, `rotate_deg = [0, 0, 0]`, `translate_mm = [0, 0, 0]`), keeping the canonical CAD mesh geometry shared cleanly across Setups.
- **Per-Setup Rigid Placement on `Setup.model_transform`:** Applies `Y-Up -> Z-Up (+90° X)`, `Center XY`, and `Drop Bottom to Z=0` directly on Setup 1 without re-tessellating or mutating the underlying mesh—ready to simulate and post-process in one click.

### Progressive Operation Captures

![Op 1 — 3D Adaptive Roughing on Rescued Z-Up STL](../images/samples/yup-stl-rescue/op_01_adaptive_3d.png)

![Op 2 — 3D Parallel 45° Surface Finishing](../images/samples/yup-stl-rescue/op_02_parallel_3d.png)

Related step-by-step guides: [Tutorial 28 (Per-Setup Model Orientation, Oriented Stock, & Multi-Setup Carryover)](../tutorials/28-per-setup-orientation-oriented-stock.md), [Tutorial 16 (Model Orientation & Positioning)](../tutorials/16-model-orientation-positioning.md), [Tutorial 09 (3D Surface Finishing)](../tutorials/09-3d-surface-finishing.md).

---

## Headless CLI Equivalent

```bash
chipcutter generate-sample-step /tmp/yup_bracket.stl --tutorial yup-stl-rescue --project-out /tmp/yup_rescue.chip.toml
chipcutter validate /tmp/yup_rescue.chip.toml --json
chipcutter simulate /tmp/yup_rescue.chip.toml --json
chipcutter build /tmp/yup_rescue.chip.toml -o /tmp/yup_gcode --post grbl
```
