[<- Back to Sample Projects Gallery](README.md)

# Triple-Helix Overhang Loft (`Indexed 3+1` & Overhang Guard)

**Category:** 4th-Axis Rotary (`A`-Axis) · **Material:** Aluminum 6061-T6 (`aluminum-6061-t6`) · **Setups:** 1 (`G54`) · **Operations:** 4

```bash
chip-gui --sample triple-helix-overhang
```

![Triple-Helix Overhang Loft — Indexed 3+1 Volumetric Tri-Dexel Carryover](../images/samples/triple-helix-overhang/hero.png)

## Overview & What It Demonstrates

This rotary overhang showcase wires ChipCutter's `Ø36 × 56 mm` **Triple-Helix Overhanging Loft** STL (`3` twisted blades curling `~41°` circumferentially to form genuine blade overhangs, plus an axial retaining shroud undercut at `+X`) into a multi-angle `Indexed 3+1` job with overhang protection and volumetric Tri-Dexel stock carryover:

| # | Operation | Strategy & Index Angle | Cutter & Guard | Highlights |
|---|---|---|---|---|
| 1 | **3D Adaptive Rough (`0°`)** | `Adaptive3D` · `Indexed3Plus1 (A = 0°)` | `Ø6.0 × 26 mm` Flat · `avoid_model_overhangs = true` | Roughs top blade sector while protecting curled overhangs and retaining shroud |
| 2 | **3D Adaptive Rough (`120°`)** | `Adaptive3D` · `Indexed3Plus1 (A = 120°)` | `Ø6.0 × 26 mm` Flat · `FromPrecedingOperations` | Volumetric cross-angle Tri-Dexel rest carryover skips stock already cleared at `0°` |
| 3 | **3D Adaptive Rough (`240°`)** | `Adaptive3D` · `Indexed3Plus1 (A = 240°)` | `Ø6.0 × 26 mm` Flat · `FromPrecedingOperations` | Completes third helical blade sector with full holder/shank clearance verification |
| 4 | **3D Parallel Finish (`0°`)** | `Parallel3D` · `Indexed3Plus1 (A = 0°)` | `Ø4.0 × 24 mm` Ball · `avoid_model_overhangs = true` | Smooth surface finishing with zero cliff-dive gouges across overhanging blade crests |

- **Automatic Overhang & Shank/Holder Protection:** Every operation enables `avoid_model_overhangs = true`, preventing vertical plunges or passes from clipping beneath the curled helical blades or the `+X` retaining shroud lip.
- **Cross-Angle `Indexed 3+1` Volumetric Tri-Dexel Carryover:** Operations at `120°` and `240°` inherit the live 3D Tri-Dexel remaining stock from preceding index angles, eliminating redundant air cutting while verifying `0` gouges and `0` shank/holder collisions.

### Progressive Operation Captures

![Op 1 — Indexed 3+1 Adaptive Roughing at A = 0°](../images/samples/triple-helix-overhang/op_01_idx_0deg.png)

![Op 2 — Indexed 3+1 Cross-Angle Carryover at A = 120°](../images/samples/triple-helix-overhang/op_02_idx_120deg.png)

![Op 3 — Indexed 3+1 Cross-Angle Carryover at A = 240°](../images/samples/triple-helix-overhang/op_03_idx_240deg.png)

Related step-by-step guides: [Tutorial 31 (Overhang-Safe Milling & Advanced CAD/Fixtures)](../tutorials/31-overhang-safe-milling-and-advanced-cad.md), [Tutorial 11 (Indexed 3+1 Milling)](../tutorials/11-indexed-3plus1-milling.md), [Tutorial 17 (Tri-Dexel Simulation & Error Metrics)](../tutorials/17-tridexel-simulation-error-metrics.md).

---

## Headless CLI Equivalent

```bash
chipcutter generate-sample-step /tmp/triple_helix.stl --tutorial triple-helix-overhang --project-out /tmp/triple_helix.chip.toml
chipcutter validate /tmp/triple_helix.chip.toml --json
chipcutter simulate /tmp/triple_helix.chip.toml --engine tri-dexel --json
chipcutter build /tmp/triple_helix.chip.toml -o /tmp/triple_helix_gcode --post linuxcnc_4axis
```
