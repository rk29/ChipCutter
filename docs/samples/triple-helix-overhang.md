[<- Back to Sample Projects Gallery](README.md)

# Triple-Helix Overhang Loft (`Indexed 3+1` & Overhang Guard)

**Category:** 4th-Axis Rotary (`A`-Axis) · **Material:** Aluminum 6061-T6 (`aluminum-6061-t6`) · **Setups:** 1 (`G54`) · **Operations:** 9

```bash
chip-gui --sample triple-helix-overhang
```

![Triple-Helix Overhang Loft — Indexed 3+1 Volumetric Tri-Dexel Carryover](../images/samples/triple-helix-overhang/hero.png)

## Overview & What It Demonstrates

This rotary overhang showcase wires ChipCutter's `Ø36 × 56 mm` **Triple-Helix Overhanging Loft** STL (`3` twisted blades curling `~41°` circumferentially to form genuine negative-draft blade overhangs, plus an axial retaining shroud undercut at `+X`, mounted in `Ø40 × 62 mm` stock with a clean `-X` chuck-side holding stub) into a full-circumference `Indexed 3+1` job with overhang protection and volumetric Tri-Dexel stock carryover:

| # | Operation | Strategy & Index Angle | Cutter & Guard | Highlights |
|---|---|---|---|---|
| 1 | **3D Adaptive Rough (`0°`)** | `Adaptive3D` · `Indexed3Plus1 (A = 0°)` | `Ø6.0 × 26 mm` Flat · `avoid_model_overhangs = true` | Roughs full `Ø40` outer flanks, both journals, and top blade sector while protecting curled overhangs and retaining shroud |
| 2 | **3D Adaptive Rough (`120°`)** | `Adaptive3D` · `Indexed3Plus1 (A = 120°)` | `Ø6.0 × 26 mm` Flat · `FromPrecedingOperations` | Volumetric cross-angle Tri-Dexel rest carryover skips stock already cleared at `0°` |
| 3 | **3D Adaptive Rough (`240°`)** | `Adaptive3D` · `Indexed3Plus1 (A = 240°)` | `Ø6.0 × 26 mm` Flat · `FromPrecedingOperations` | Completes third roughing sector with full chuck & holder/shank clearance verification |
| 4–9 | **3D Waterline Finish (`0° / 60° / 120° / 180° / 240° / 300°`)** | `Waterline3D` · `Indexed3Plus1` (`60°` steps) | `Ø3.0 × 22 mm` Ball · `avoid_model_overhangs = true` | Full-circumference adaptive cusp-limited Z-level finishing reaches beneath all three curled blade overhangs and finishes both journals cleanly with `0` gouges |

- **Automatic Overhang & Shank/Holder Protection:** Every operation enables `avoid_model_overhangs = true`, preventing vertical plunges or lateral passes from clipping beneath the curled helical blades or the `+X` retaining shroud lip (`0` crashes, `0` shank/holder collisions, `max_gouge <= 0.001 mm`).
- **Cross-Angle `Indexed 3+1` Volumetric Tri-Dexel Carryover:** Roughing operations at `120°` and `240°` inherit the live 3D Tri-Dexel remaining stock from preceding index angles, eliminating redundant air cutting across the `Ø40` cylinder while keeping the `-X` chuck-side holding stub intact (`ToolCenterOnBoundary` window `X ∈ [-24.5, +32.0]` clears the chuck face at `X = -31.0` while walking completely past the `+X` free end).
- **Verified Tri-Dexel Metrology:** Cuts **Part Error Volume** down to **`~5.9%` (`~1,734 mm³`)** — leaving only the physically unreachable axial shroud undercut cavity (`X ∈ [+19, +22.5]`) and the intentional `-X` chuck stub — with **`~67.8%` In-Tolerance** (`±0.050 mm`, `~79%` of all straight-cutter-reachable surface area) and **`0.000 mm³` gouge volume**.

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
