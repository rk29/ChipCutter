[<- Back to Tutorials Index](README.md)

# Tutorial 29: Off-Axis 4th-Axis Rotary Machining & Built-In Rotary Fixtures

## 1. Goal & What You'll Learn

Machining concentric turned shafts on a 4th axis is only half the story. Real benchtop 4th-axis jobs — such as multi-throw **eccentric crankshafts**, **offset cams**, or **square/rectangular bar stock** chucked in a 4-jaw rotary unit — introduce four challenges that break naive cylindrical CAM:

1. **Box-Stock Corners Exceed Nominal Part Radius:** An `80 × 40 × 40 mm` square blank has corners at `R = 28.28 mm` (`sqrt(20² + 20²)`) even when the inscribed circle is only `R = 20 mm`.
2. **Off-Axis Centerline Voids:** Between eccentric crank webs, the rotary centerline (`r = 0`) is open air, breaking polar cylindrical heightmap assumptions and simple vertical drop-cutter sweeps.
3. **Chuck, Jaws, & Tailstock Collision Hazards:** A 4th-axis headstock, stepped jaws, and live-center tailstock sit millimeters from the tool and holder.
4. **Non-`X` Rotary Axes (`Y/B` and `Z/C`):** Many benchtop CNCs (like the **Makera Z1**) mount the 4th-axis unit along **`Y` (`B`-axis)** or as a rotary table along **`Z` (`C`-axis)**.

In this tutorial you will work through both **`X/A`-axis** (`--sample rotary-crankshaft-fixture` on **Makera Carvera Air**) and **`Y/B`-axis** (`--sample rotary-b-axis-fixture` on **Makera Z1**) workflows:

- Configuring built-in watertight **`RotaryModule`** fixtures (`CarveraAir4thAxis` / `MakeraZ14thAxis`, 4-jaw Sanou K02-50 vs. 3-jaw chucks, `Forward` / `Reverse` jaws, `Stock Grip Depth` auto-opening jaws, optional tailstock & base plate).
- Using bidirectional **`[4th Axis]` <-> `[Fixtures]`** sync and 1-click **`Center WCS on Rotary Axis`**.
- Reserving a `-X` holding stub with per-axis **`FixedBox`** alignment and leveraging circumscribed **`StockTop`** multi-depth box-corner roughing.
- Finishing eccentric crankpins with off-axis lateral void probing (`Simultaneous 4-Axis (X+Y+Z+A)`).
- Inspecting volumetric **Tri-Dexel** metrology that separates the machined part window from the unmachined chuck holding stub, with `0` Rule 6 `FixtureCollision` alerts.

![Eccentric Crankshaft & 4th-Axis Rotary Fixture — Carvera Air 4-Jaw Chuck & Tailstock](../images/samples/rotary-crankshaft-fixture/hero.png)

---

## 2. Prerequisites & Starter Projects

This tutorial pairs **two built-in rotary fixture showcases** ready to inspect immediately:

```bash
# Part A — X/A-Axis Off-Axis Eccentric Crankshaft on Makera Carvera Air (Epoxy / Tooling Board):
chip-gui --sample rotary-crankshaft-fixture

# Part B — Y/B-Axis Rotary Module Fixture on Makera Z1 (Machinable Wax):
chip-gui --sample rotary-b-axis-fixture
```

*(See also [Sample Gallery: Eccentric Crankshaft & 4th-Axis Rotary Fixture](../samples/rotary-crankshaft-fixture.md) and [Sample Gallery: 4th-Axis B-Axis Rotary Fixture](../samples/rotary-b-axis-fixture.md).)*

---

## 3. Step-by-Step GUI Walkthrough

### Part A — Off-Axis Eccentric Crankshaft (`X/A`-Axis on Makera Carvera Air)

#### Step 1 — Configure `CarveraAir4thAxis` 4-Jaw Fixture & Bidirectional Sync

1. Launch `chip-gui --sample rotary-crankshaft-fixture` and select **`Setup 1`** in the **CAM Browser**.
2. Open **`Setup Inspector -> [4th Axis]`**:
   - Confirm **`Rotary Drive Mode`** is **`Simultaneous 4-Axis (X+Y+Z+A)`**, **`Rotary Axis`** is **`X Axis (A-Axis)`**, and **`Chuck Side`** is **`Negative (-X)`**.
   - Notice the 1-click **`Center WCS on Rotary Axis`** button: if your stock or model is ever offset transversely from the rotary centerline, clicking it centers the perpendicular WCS anchors (`Y` and `Z` for an `X/A` rotary) and zeroes transverse offsets in one atomic Undoable step.
   - If you are building a rotary Setup from scratch, click **`Add 4th-Axis Rotary Fixture...`** right from `[4th Axis]` (or **`+ 4th-Axis Rotary Module`** on **`[Fixtures]`**) to attach a full 3D collision assembly matched to your active machine.
3. Switch to **`Setup Inspector -> [Fixtures]`** and inspect the attached **`CarveraAir4thAxis`** **`RotaryModule`** fixture:
   - **Chuck Kind:** Toggle **`4-Jaw (Sanou K02-50)`** (ideal for square/rectangular box blanks!) vs. **`3-Jaw`** (round bar stock).
   - **Jaw Orientation:** **`Forward`** (external gripping up to `~48 mm`) vs. **`Reverse`** (large external diameters / wide stepped grip).
   - **`Stock Grip Depth` (`10.0 mm`):** Controls how far the chuck jaws bite onto the `-X` stub. Watch the 3D jaws **auto-open radially** to hug the exact stock envelope without manual jaw coordinates!
   - **Optional Hardware:** Toggle **`Include Tailstock`** (live center at `+X`) and **`Include Base Plate`**, and confirm **`Auto-Avoid Fixtures on Rapids`** is checked.
   - **Bidirectional Sync:** Changing **`Rotary Axis`** (`X`/`Y`/`Z`), **`Chuck Side`** (`-`/`+`), or chuck dimensions in **`[4th Axis]`** automatically updates the `RotaryModule` in **`[Fixtures]`** — and vice versa!

![Setup 1 Fixtures Tab — Carvera Air 4-Jaw Rotary Module & Tailstock](../images/tutorials/29-off-axis-rotary-and-rotary-fixtures/01-rotary-fixture-setup.png)

![Setup 1 4th Axis Tab — Simultaneous 4-Axis (X/A) & Center WCS on Rotary Axis](../images/tutorials/29-off-axis-rotary-and-rotary-fixtures/02-rotary-axis-tab.png)

#### Step 2 — Box-Stock Holding Stub & Per-Axis `FixedBox` Alignment

1. Open **`Setup Inspector -> [Stock]`**:
   - The raw blank is **`Fixed-Size Box Stock`**: **`80 × 40 × 40 mm`** in **Epoxy / Tooling Board** (`epoxy-tooling-board`, one of ChipCutter's 13 built-in materials).
   - Inspect **`XY Alignment = Per-Axis`**:
     - **`X`:** `OffsetFromMin = 14.0 mm` (positions the `80 mm` bar across `X ∈ [-40, +40]` while the crankshaft spans `X ∈ [-26, +26]`). This reserves a clean **`14 mm` `-X` chuck holding stub** (`X ∈ [-40, -26]`) for the `10 mm` jaw grip plus `4 mm` axial tool clearance, and keeps the `+X` end clear for the tailstock live center.
     - **`Y`:** `Center` and **`Z Alignment`:** `Center` — centering the blank symmetrically on the `A`-axis centerline.
2. Also check **`[WCS & Post]` -> Model Orientation & Placement (This Setup)**: the crankshaft is clocked `15°` around `X` directly on the Setup without editing the source STL!

#### Step 3 — Circumscribed `StockTop` Roughing & Off-Axis Void Probing

1. Select **Op 1 — Box-Stock Crankshaft Roughing (`Rotary2Linear`, `ContinuousSpiral`)**:
   - Cutter: `Ø3.175 × 24 mm` 1FL O-Flute using **`Auto (Derived from Epoxy / Tooling Board)`** (`__auto_material__`).
   - Because the stock is a `40 × 40 mm` square blank, ChipCutter resolves rotary **`StockTop`** automatically from the **circumscribed corner radius** (`R = sqrt(20² + 20²) = 28.28 mm`), stepping down in controlled `3.0 mm` radial passes (`2.4 mm` stepover, `0.25 mm` radial / `0.20 mm` axial stock-to-leave) so the cutter never slams full-depth into square corners.
   - In **`[Geometry]` -> `4th-Axis Rotary Cutting Area (-U / +U)`**, the axial boundary uses **`Model Bounds`** with **`Tool Center on Boundary`** across `X ∈ [-26, +26]`: the cutter trims both journal end faces cleanly without leaving unmachined end collars while maintaining `2.41 mm` clearance from the `-X` chuck jaws (`X = -30 mm`) and leaving the `-X` chuck stub and `+X` tailstock stub intact.

![Op 1 — Box-Stock Circumscribed StockTop Multi-Depth Roughing](../images/tutorials/29-off-axis-rotary-and-rotary-fixtures/03-crankshaft-box-rough.png)

2. Select **Op 2 — Off-Axis Crankshaft Finishing (`Rotary4AxisSim`, `HelicalFlowline`, `SurfaceNormalAutoTilt`)**:
   - Cutter: `Ø3.175 × 24 mm` 2FL Ball using **`Auto (Derived)`**, **`Bottom Height = Model Bottom`** (enabling safe under-axis ball-tip dipping below centerline), **`Model Bounds` + `Tool Center on Boundary`**, **`1.0 mm`** circumferential stepover, and **`20°`** max auto-tilt.
   - Using **`Axial / Helical Flowline`** (`HelicalFlowline`) sweeps axially along `X` at `0.25 mm` sample pitch so the cutter climbs every vertical `90°` crank web cheek cleanly instead of bridging across step transitions, while ChipCutter's off-axis kernel performs **centerline-void lateral probing** and under-axis equator clearance to finish both `180°`-opposed `R = 5 mm` crankpins at `Z = ±9 mm` to **`89.3%` In-Tol (`±0.050 mm`)**, **`1.27%` (`223.2 mm³`)** part error volume, and **`0.003 mm`** max gouge.

![Op 2 — Off-Axis Void-Probing 4-Axis Ball-Nose Finishing](../images/tutorials/29-off-axis-rotary-and-rotary-fixtures/04-crankshaft-offaxis-finish.png)

---

### Part B — `Y/B`-Axis Rotary Setup (`Makera Z1`) & `Z/C` Guidance

1. Now open the second built-in showcase:
   ```bash
   chip-gui --sample rotary-b-axis-fixture
   ```
2. Inspect how **`Makera Z1` (`carvera-z1`)** runs its 4th axis along **`Y` (`B`-axis)** in **Machinable Wax** (`machinable-wax`):
   - **`[WCS & Post]` -> Model Orientation & Placement (This Setup):** Rotates the standard `X`-aligned `Ø40 × 80 mm` shaft STL **`+90°` around `Z`** directly on Setup 1 so the shaft axis aligns with `Y` without modifying the source STL.
   - **`[4th Axis]` & `[Fixtures]`:** **`Rotary Axis = Y Axis (B-Axis)`** and **`MakeraZ14thAxis`** 4-jaw chuck + tailstock are aligned along `Y` (`stock_grip_depth = 10 mm`).
   - **Operations (5 total):**
     1. **Op 1 (`Rotary2Linear`, `Z+Y+B`):** Continuous `0.7 mm` spiral surfacing across the collar groove, 3-lobe cam, and right journal (`Y ∈ [-5, +36]`).
     2. **Ops 2–5 (`Pocket2D`, `Indexed 3+1` at `B = 0°`, `90°`, `180°`, and `270°`):** All four cardinal wrench flats along `Y ∈ [-25, -6]` safely clear of the `-Y` chuck jaws (`0` crashes, `0` fixture collisions, `0.010 mm` max gouge, `60.2%` In-Tol, `3.95%` error volume).
   - **Vertical Rotary Tables (`Z/C`-Axis):** For tombstone or horizontal rotary table jobs where the platter spins around machine `Z`, select **`Rotary Axis = Z Axis (C-Axis)`** on `[4th Axis]`; ChipCutter automatically emits **`C`** rotary words and resolves radial clearance in the XY plane.

![4th-Axis B-Axis Rotary Fixture — Makera Z1 4-Jaw Chuck along Y-Axis](../images/tutorials/29-off-axis-rotary-and-rotary-fixtures/05-b-axis-makera-z1-fixture.png)

![Op 1 — B-Axis Continuous Spiral Surfacing over Collar & Cam](../images/samples/rotary-b-axis-fixture/op_01_b_axis_rough.png)

![Ops 2–5 — B-Axis Indexed 3+1 Cardinal Wrench Flats (B0° / B90° / B180° / B270°)](../images/samples/rotary-b-axis-fixture/op_02_b_axis_indexed.png)

---

## 4. Key Parameters & Engineering Takeaways

| Parameter | Recommended Setting | Engineering Impact |
|---|---|---|
| `FixtureKind::RotaryModule` Preset | `CarveraAir4thAxis` / `MakeraZ14thAxis` | Generates watertight 3D headstock, jaws, tailstock, & base plate checked by Rule 6 `FixtureCollision`. |
| `Chuck Kind` | `4-Jaw` (box/eccentric) · `3-Jaw` (round bar) | Independent/reversible 4-jaw chucks hold square billets rigidly and auto-open radially to match stock bounds. |
| `Stock Grip Depth` | `10.0–12.0 mm` | Defines jaw engagement onto the holding stub; add `>= 4 mm` extra stub length for cutter/collet clearance. |
| `Center WCS on Rotary Axis` | Click once on `[4th Axis]` | Guarantees WCS `(0, 0)` lies dead-center on the physical rotary centerline (`Y=0, Z=0` for `A`; `X=0, Z=0` for `B`). |
| `Auto-Avoid Fixtures on Rapids` | **Enabled (`true`)** | Automatically lifts rapid transitions above the chuck body, jaws, and tailstock safety clearance halo. |
| Simulation Engine for Off-Axis Parts | **Tri-Dexel (Volumetric 3D)** | Polar cylindrical heightmaps cannot represent centerline voids under eccentric crankpins; Tri-Dexel models full 3D voids and scopes metrology to the machined part window. |

---

## 5. Generate (`Ctrl+G`) & Tri-Dexel Part-Window Metrology

1. Press **`Ctrl+G`** on `rotary-crankshaft-fixture` (and then on `rotary-b-axis-fixture`).
2. Note that if you run fast polar `CylindricalStock` heightmap simulation on the eccentric crankshaft, ChipCutter emits a clear advisory warning explaining that polar heightmaps cannot model under-axis voids (`Off-Axis Rotary Geometry (Polar Limitation)`).
3. Switch **`Settings -> Simulation`** (`Ctrl+,`) to **`Tri-Dexel (Volumetric 3D)`** and run simulation:
   - Verify **`0 Crashes`**, **`0 Gouges`** (`0.003 mm` max gouge), and **`0 Fixture Collisions`** (Rule 6 confirms the tool, shank, and holder clear the 4-jaw chuck and tailstock on every pass and rapid).
   - Inspect the **Error Volume / Metrology** panel: ChipCutter reports **scoped part-window `RMS` (`0.188 mm`), `Part Err Vol` (`223.2 mm³` / `1.27%`), and `In-Tol %` (`89.3%` at `±0.050 mm`)** separately from the intact **`40,165 mm³`** holding stub, so your intentional chuck stub never pollutes surface-accuracy metrics!

---

## 6. Post-Processing (`A`-Word & `B`-Word G-Code) & Troubleshooting

1. Post **`rotary-crankshaft-fixture`** with **`grblhal_4axis`** (or **`linuxcnc_4axis`**) and inspect `[G-Code Preview]`: you will see `G93` inverse-time feeds and smooth simultaneous `X Y Z A` blocks within the `<= 80` char controller line limit.
2. Post **`rotary-b-axis-fixture`** with **`grblhal_4axis`** (or **`linuxcnc_4axis`**) and verify native **`B`-word** emission (`B0`, `B90`, `B180`, `B270`, and continuous `Y Z B` spiral blocks).

### Troubleshooting

- **"Rule 6 flags a `FixtureCollision` near the chuck jaws."** — Increase your `-X` / `-Y` holding stub offset (`FixedBox` Per-Axis `OffsetFromMin`), reduce `Stock Grip Depth` slightly, or tighten the operation's **`4th-Axis Rotary Cutting Area (-U / +U)`** axial margin away from the chuck face.
- **"Polar heightmap warns about centerline voids on my cam/crankshaft."** — Switch simulation to **`Tri-Dexel (Volumetric 3D)`** (or pass `--engine tri-dexel` in the CLI).
- **"My `Y`-axis rotary still outputs `A` words."** — Confirm **`Setup Inspector -> [4th Axis] -> Rotary Axis`** is set to **`Y Axis (B-Axis)`** (and `Axis Letter` is `Auto` or `B`).

---

## 7. Headless CLI Equivalent (`chipcutter`)

```bash
# 1. Generate, verify, & post the Carvera Air X/A-axis crankshaft + 4-jaw fixture showcase
chipcutter generate-sample-step /tmp/crankshaft.stl \
  --tutorial rotary-crankshaft-fixture \
  --project-out /tmp/crankshaft.chip.toml
chipcutter workholding list /tmp/crankshaft.chip.toml --json
chipcutter validate /tmp/crankshaft.chip.toml --json
chipcutter simulate /tmp/crankshaft.chip.toml --engine tri-dexel --report /tmp/crank_report.json --json
chipcutter build /tmp/crankshaft.chip.toml -o /tmp/crank_gcode --post grblhal_4axis

# 2. Generate, verify, & post the Makera Z1 Y/B-axis rotary fixture showcase
chipcutter generate-sample-step /tmp/b_axis.stl \
  --tutorial rotary-b-axis-fixture \
  --project-out /tmp/b_axis.chip.toml
chipcutter validate /tmp/b_axis.chip.toml --json
chipcutter simulate /tmp/b_axis.chip.toml --engine tri-dexel --json
chipcutter build /tmp/b_axis.chip.toml -o /tmp/b_axis_gcode --post grblhal_4axis

# 3. Author a rotary fixture from scratch on any Setup (Carvera Air X/A or Makera Z1 Y/B)
chipcutter generate-sample-step /tmp/shaft_empty.stl \
  --tutorial 10-rotary-axial \
  --project-out /tmp/shaft_empty.chip.toml \
  --empty-project --machine carvera-z1
chipcutter setup set-rotary /tmp/shaft_empty.chip.toml --mode indexed --axis b --chuck-side negative --json
chipcutter workholding add-rotary /tmp/shaft_empty.chip.toml \
  --preset makera-z1 --axis y --chuck 4-jaw --jaws forward --tailstock --json
```

---

## Next Steps

- Continue to [Tutorial 30: Unified Global Tool Library, 13 Materials, & `Auto (Derived)` Presets](30-global-tool-library-auto-presets.md) to learn how `epoxy-tooling-board`, `machinable-wax`, and `Auto (Derived)` presets powered both rotary jobs above.
- Revisit [Tutorial 10: 4th-Axis Rotary Wrapping & Surfacing](10-rotary-wrapping-surfacing.md), [Tutorial 11: Indexed 3+1 Milling](11-indexed-3plus1-milling.md), and [Tutorial 12: Simultaneous 4-Axis Milling](12-simultaneous-4axis-milling.md) for deeper strategy tuning.
