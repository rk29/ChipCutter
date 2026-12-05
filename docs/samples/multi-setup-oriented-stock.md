[<- Back to Sample Projects Gallery](README.md)

# Multi-Setup Oriented Stock & Body Isolation (`Milo v1.5`, `G54` -> `G55`)

**Category:** Workholding & Multi-Setup Stock Carryover · **Machine:** Milo v1.5 (`milo-1.5`) · **Material:** Aluminum 6061-T6 (`aluminum-6061-t6`) · **Setups:** 2 (`G54`, `G55`) · **Operations:** 3

```bash
chip-gui --sample multi-setup-oriented-stock
```

![Multi-Setup Oriented Stock & Body Isolation — Op 2 Flipped Tri-Dexel Carryover](../images/samples/multi-setup-oriented-stock/hero.png)

## Overview & What It Demonstrates

This two-setup STEP assembly showcase demonstrates Phase 34's **multi-body target isolation (`Setup.target_bodies`)**, **independent per-setup `Setup.model_transform`**, and **tilted/rotated `Setup.stock_transform`** with automatic volumetric Tri-Dexel promotion and Op 1 -> Op 2 stock carryover on **Milo v1.5**:

| Setup | Work Offset | Pose & Stock Orientation | Operations |
|---|---|---|---|
| **Setup 1 — Op 1 Tilted Blank & Body 0** | `G54` | `target_bodies = [BodyId(0)]` · `model_transform = [0°, 0°, 15°]` · `stock_transform = [0°, 4°, 15°]` (tilted OBB) | 1. Face Tilted Blank Top (`StockTop -> ModelTop`) · 2. Clear Body 0 Housing Pocket (`42 × 30 × 8 mm`) |
| **Setup 2 — Op 2 180° Flipped Carryover** | `G55` | Same shared `CadDocument` (zero cloning) · `target_bodies = [BodyId(0)]` · `model_transform = [180°, 0°, 0°]` · `carryover_from_setup_id = "setup_1"` | 3. Face Underside Hat Stock from carried-over Op 1 Tri-Dexel stock |

- **Multi-Body Assembly Isolation (`Setup.target_bodies`):** The STEP file contains two separate `CLOSED_SHELL` solids (`BodyId(0)` = `70 × 50 × 20 mm` housing block; `BodyId(1)` = `22 × 22 × 12 mm` companion spacer offset along `+X`). Selecting `BodyId(0)` isolates stock framing, WCS bounds, and simulation strictly to the housing block.
- **Tilted Stock Orientation & Auto-Tri-Dexel Promotion:** Tilting `Setup.stock_transform` by `4°` around `Y` (and clocking `15°` around `Z`) automatically promotes simulation to volumetric `Tri-Dexel` and anchors `StockBoxPoint` WCS cleanly to the oriented bounding box (OBB).
- **Zero-Copy Per-Setup Flip & Carryover:** Setup 2 flips `BodyId(0)` `180°` around `X` via its own `Setup.model_transform` without duplicating CAD geometry and carries over the exact remaining Tri-Dexel solid from Setup 1.

### Setup & Progressive Operation Captures

![Setup 1 — Tilted Oriented Stock & Body 0 Isolation](../images/samples/multi-setup-oriented-stock/setup_01_oriented_stock.png)

![Setup 1, Op 1 — Face Tilted Blank Top](../images/samples/multi-setup-oriented-stock/setup_01_op_01_face.png)

![Setup 1, Op 2 — Clear Body 0 Housing Pocket](../images/samples/multi-setup-oriented-stock/setup_01_op_02_pocket.png)

![Setup 2, Op 1 — 180° Flipped Underside Hat Facing with Tri-Dexel Carryover](../images/samples/multi-setup-oriented-stock/setup_02_op_01_flipped_carryover.png)

Related step-by-step guides: [Tutorial 28 (Per-Setup Model Orientation, Oriented Stock, & Multi-Setup Carryover)](../tutorials/28-per-setup-orientation-oriented-stock.md), [Tutorial 16 (Model Orientation & Positioning)](../tutorials/16-model-orientation-positioning.md), [Tutorial 17 (Tri-Dexel Simulation & Error Metrics)](../tutorials/17-tridexel-simulation-error-metrics.md).

---

## Headless CLI Equivalent

```bash
chipcutter generate-sample-step /tmp/multibody.step --tutorial multi-setup-oriented-stock --project-out /tmp/oriented_stock.chip.toml
chipcutter validate /tmp/oriented_stock.chip.toml --json
chipcutter simulate /tmp/oriented_stock.chip.toml --all-setups --engine tri-dexel --json
chipcutter build /tmp/oriented_stock.chip.toml -o /tmp/oriented_gcode --post grbl
```
