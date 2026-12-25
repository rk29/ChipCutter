[<- Back to Sample Projects Gallery](README.md)

# Vertical-Face Bar Rounding & Open Step

**Category:** 3D STEP Solids · **Material:** Aluminum 6061-T6 (`aluminum-6061-t6`) · **Setups:** 1 (`G54`) · **Operations:** 2

```bash
chip-gui --sample vertical-wall-bar-rounding
```

![Vertical-Face Bar Rounding & Open Step — Finished Simulation](../images/samples/vertical-wall-bar-rounding/hero.png)

## Overview & What It Demonstrates

This machinist-focused 3D STEP showcase demonstrates **open 2D pocketing directly from a single vertical face**—eliminating the need to sketch helper boundaries or select horizontal floors when rounding off a saw-cut rectangular bar or clearing an open vertical shoulder. Starting from exact `80 × 30 × 14 mm` rectangular 6061-T6 aluminum flat bar stock, two single-face operations machine both a convex cylindrical bar end and a planar vertical step shoulder cleanly from free air:

| # | Operation | Strategy | Cutter & Preset | Highlights |
|---|---|---|---|---|
| 1 | **Round +X Bar End (Single Convex Cylindrical Face)** | `2D Adaptive` (`Pocket2D` Adaptive) | `Ø6.0 mm` 3FL Flat Endmill · `Aluminum 6061` | Selects **only** the single `R15.0 mm` convex vertical cylindrical end face (`Z ∈ [0, 14]`), partitions the stock XY half-space automatically, plunges in free air outside the stock, and applies tangent overrun past both bar edges for **zero corner cusps** |
| 2 | **Clear -X Step Shoulder (Single Vertical Planar Face)** | `2D Pocket` (`ContourParallel`) | `Ø6.0 mm` 3FL Flat Endmill · `Aluminum 6061` | Selects **only** the single vertical planar shoulder wall (`X = 18.0 mm`, `Z ∈ [8, 14]`), infers `Top Z` / `Bottom Z` automatically via `FromSelection`, and clears the `18 × 30 × 6 mm` open step from free air with zero part gouges |

- **Automatic XY Half-Space Partitioning & Anti-Gouge Subtraction:** Selecting any vertical planar, convex/concave cylindrical, or vertical extruded face automatically projects the wall curve onto XY, splits the stock footprint along the air-side outward normal, subtracts the solid part Z-slab to protect adjacent walls, and displays a live teal clearing overlay on the **`[Geometry]`** tab.
- **Exact `G2`/`G3` Arc Preservation & Zero Corner Cusps:** Convex cylindrical walls extend tangentially past the stock boundary before linking so the cutter rolls smoothly off the bar edges without leaving triangular corner cusps or vertical dwell marks.

### Live Geometry Preview & Progressive Operation Captures

![Op 1 [Geometry] — Live Teal Vertical-Wall Open-Pocket Clearing Preview](../images/samples/vertical-wall-bar-rounding/geometry_vertical_cyl_preview.png)

![Op 1 — Round +X Bar End Completed (Zero Corner Cusps)](../images/samples/vertical-wall-bar-rounding/op_01_round_bar_end.png)

![Op 2 — Clear -X Step Shoulder Completed](../images/samples/vertical-wall-bar-rounding/op_02_step_shoulder.png)

---

## Headless CLI Equivalent

```bash
chipcutter generate-sample-step /tmp/vertical_wall_bar_rounding.step --tutorial vertical-wall-bar-rounding --project-out /tmp/bar_rounding.chip.toml
chipcutter validate /tmp/bar_rounding.chip.toml --json
chipcutter simulate /tmp/bar_rounding.chip.toml --json
chipcutter build /tmp/bar_rounding.chip.toml -o /tmp/bar_rounding_gcode --post linuxcnc
```

See also [Tutorial 34: Open 2D Pocketing from a Single Vertical Face](../tutorials/34-open-pocket-vertical-face.md).
