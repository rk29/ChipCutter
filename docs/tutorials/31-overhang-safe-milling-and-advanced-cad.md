[<- Back to Tutorials Index](README.md)

# Tutorial 31: Overhang-Safe Milling, Face-Anchored Sketches, Multi-Body Filtering, Boss Clearing, & Imported 3D Fixtures

## 1. Goal & What You'll Learn

Once you move beyond simple single-body prismatic blocks, real shop assemblies quickly demand five advanced CAD/CAM workflows:

1. **Overhang-Safe 3D Milling (`Avoid Model Overhangs`) & Cross-Angle `Indexed 3+1` Volumetric Carryover:** Protecting curled helical blades and retaining shroud undercuts from vertical plunge/pass gouges while carrying remaining Tri-Dexel stock across `0° / 120° / 240°` rotary index angles (`--sample triple-helix-overhang`).
2. **Boss Clearing (`ClearOutsideSelectedToStock`):** Selecting only a proud raised boss loop and clearing all surrounding stock down to a stepped deck with open-air entry (`--sample reach-measure-bosses`).
3. **Associative 2D Sketches Anchored to 3D STEP Faces (`SketchAnchor::PlanarFace`):** Sketching directly onto stepped 3D planar faces so sketch Z elevation and XY orientation stay associative across CAD reloads (`Ctrl+R`).
4. **Multi-Body STEP Target Filtering (`Setup.target_bodies`):** Isolating one or more `CLOSED_SHELL` solid bodies inside a multi-body STEP assembly without splitting CAD files (`--sample multi-setup-oriented-stock`).
5. **Imported 3D Fixture Collision Bodies (`ModelRole::Fixture` + `FixtureKind::ImportedModel`):** Attaching an external `.stl` or `.step` stop block, soft jaw, or custom jig so it is excluded from raw stock bounds and part gouge checks while strictly enforced by Rule 6 `FixtureCollision` and `Auto-Avoid Fixtures on Rapids`.

![Triple-Helix Overhang Loft — Indexed 3+1 Volumetric Tri-Dexel Carryover](../images/tutorials/31-overhang-safe-milling-and-advanced-cad/01-triple-helix-overhang-sim.png)

---

## 2. Prerequisites & Starter Projects

This tutorial uses two built-in showcase projects (plus a cross-reference to the 2-body STEP assembly from Tutorial 28):

```bash
# Part A — Overhang-Safe Indexed 3+1 Milling on the Triple-Helix Loft:
chip-gui --sample triple-helix-overhang

# Parts B, C, & E — Boss Clearing, Planar-Face Sketch, Reach/Measure, & Imported Stop Block:
chip-gui --sample reach-measure-bosses

# Part D — Multi-Body STEP Target Body Isolation (2 CLOSED_SHELL solids):
chip-gui --sample multi-setup-oriented-stock
```

*(See also [Sample Gallery: Triple-Helix Overhang Loft](../samples/triple-helix-overhang.md) and [Sample Gallery: Reach / Measure Block, Boss Clearing & Imported Stop Fixture](../samples/reach-measure-bosses.md).)*

---

## 3. Step-by-Step GUI Walkthrough

### Part A — Overhang-Safe 3D Milling (`Avoid Model Overhangs`) & Cross-Angle `Indexed 3+1`

1. Launch `chip-gui --sample triple-helix-overhang`.
2. Inspect the `Ø36 × 56 mm` **Triple-Helix Overhanging Loft** mesh in the 3D viewport:
   - Three twisted blades curl `~41°` circumferentially to create genuine negative-draft overhangs, plus an axial retaining shroud lip at `+X`.
   - Naive 3D toolpaths drop vertically past the overhanging blade tips and gouge the underside of the curled blades or clip the retaining shroud.
3. Select **Op 1 — 3D Adaptive Rough (`0°`)** and open **`Operation Inspector -> [Passes]`**:
   - Confirm **`Avoid Model Overhangs`** (`passes.avoid_model_overhangs = true`) is checked.
   - This activates ChipCutter's overhang & shank/holder guard so no vertical plunge or lateral pass dives underneath overhanging upper geometry.
4. Select **Op 2 (`120°`)** and **Op 3 (`240°`)** and open **`[Passes] -> Rest Machining`** and **`[Geometry]`**:
   - Both operations run **`Indexed 3+1`** at `A = 120°` and `A = 240°` with **`Rest Source = From Preceding Operations`** and **`Avoid Model Overhangs`** enabled.
   - During toolpath generation and simulation, ChipCutter carries the live volumetric **Tri-Dexel** remaining stock across rotary index angles — skipping material already cleared at `0°` and `120°` so air cutting drops dramatically!
5. Select **Ops 4–9 — 3D Waterline Finish (`0° / 60° / 120° / 180° / 240° / 300°`)** (`Ø3.0 mm` Ball): confirm **`Avoid Model Overhangs`** and adaptive cusp-limited Z-levels finish all three curled overhanging blades, hub valleys, retaining shroud exterior, and both journals cleanly while leaving only the intentional `-X` chuck-side holding stub and the physically unreachable axial shroud undercut cavity.

![Op 1 — Indexed 3+1 Adaptive Roughing at A = 0°](../images/samples/triple-helix-overhang/op_01_idx_0deg.png)

![Op 2 — Indexed 3+1 Cross-Angle Carryover at A = 120°](../images/samples/triple-helix-overhang/op_02_idx_120deg.png)

![Op 3 — Indexed 3+1 Cross-Angle Carryover at A = 240°](../images/samples/triple-helix-overhang/op_03_idx_240deg.png)

---

### Part B — Boss Clearing (`ClearOutsideSelectedToStock`)

1. Launch `chip-gui --sample reach-measure-bosses` (configured on **Makera Z1** in **Acetal / Delrin**).
2. Select **Op 1 — Clear Outside Top Boss to Stock (`2D Pocket`)** and open **`Operation Inspector -> [Geometry]`**:
   - Only the single raised **`30 × 22 × 6 mm` central boss** face/loop is selected.
   - Switch **`Pocket Boundary Mode`** to **`Outside Selected Bosses (To Stock)`** (`PocketBoundaryMode::ClearOutsideSelectedToStock`).
   - Watch the **live 3D boundary preview** invert automatically: instead of cutting *inside* the selected loop, ChipCutter treats the selection as a protected standing boss and clears all stock material *outside* it out to the Setup Stock XY boundary with smooth open-air entry from the billet perimeter!

![Reach / Measure Block, Boss Clearing & Imported Stop Fixture — Makera Z1](../images/samples/reach-measure-bosses/hero.png)

![Op 1 — Clear Outside Top Boss to Stock (Geometry Tab & 3D Boundary Preview)](../images/tutorials/31-overhang-safe-milling-and-advanced-cad/02-boss-clearing-geometry.png)

---

### Part C — Associative 2D Sketches on 3D STEP Planar Faces (`SketchAnchor::PlanarFace`)

1. Still in `reach-measure-bosses`, expand **`Sketches`** in the left **CAM Browser** and click the face-anchored sketch driving **Op 4 — Trace Associative Planar-Face Sketch**.
2. Open the **Sketch Inspector**:
   - Confirm **`Anchor Mode`** is **`Planar 3D Face`** (`SketchAnchor::PlanarFace`), bound directly to the stepped `Z = 16 mm` STEP deck face (`Origin Mode = Face Centroid` or `Setup WCS Projected`, optional in-plane **`Clocking (°)`**).
   - To create a new face-anchored sketch yourself: select any planar 3D face on a STEP model, click **`+ Sketch`** in the top toolbar, and choose **`Anchor to Selected Planar Face`**.
   - Because the sketch stores the face's `GeometricSignature`, reloading a revised STEP file (`Ctrl+R`) where the stepped deck moves from `Z = 16 mm` to `Z = 14 mm` automatically re-anchors the sketch plane and updates downstream toolpaths without manual Z edits!

![Sketch Inspector — Associative Planar-Face Sketch Anchored to Stepped STEP Deck](../images/tutorials/31-overhang-safe-milling-and-advanced-cad/03-planar-face-sketch-inspector.png)

![Op 4 — Trace Associative Planar-Face Sketch on Stepped Deck](../images/samples/reach-measure-bosses/op_04_face_sketch_trace.png)

---

### Part D — Multi-Body STEP Target Filtering (`Setup.target_bodies`)

1. Open `chip-gui --sample multi-setup-oriented-stock` (or any multi-solid STEP assembly) and select **`Setup 1`**.
2. Open **`Setup Inspector -> [WCS & Post]`** and expand **`Target Bodies`**:
   - Uncheck **`All Part Bodies`** to see every `CLOSED_SHELL` solid listed individually with its body ID and bounding dimensions (`Body 0` housing block vs. `Body 1` companion spacer).
   - Check only the solid(s) machined in this Setup (`Body 0`). Excluded bodies stay visible as muted reference geometry while stock sizing, 3D surface drop-cutters, and gouge checks focus strictly on the selected target bodies.

---

### Part E — Imported 3D Fixtures (`ModelRole::Fixture` + `FixtureKind::ImportedModel`)

1. Return to `chip-gui --sample reach-measure-bosses` and inspect two places:
   - Under **`Models`** in the **CAM Browser**, click **`31-step-stop-fixture.stl`**: its **`Model Role`** is set to **`Fixture`** (`ModelRole::Fixture`), so it is automatically **excluded** from target part stock bounds and target part gouge checking.
   - Under **`Setup 1 -> Setup Inspector -> [Fixtures]`**, inspect **`L-Corner Machined Stop Block (STL)`** (`FixtureKind::ImportedModel`): positioned cleanly outside the `-X / -Y` stock corner with a `1.0 mm` safety clearance halo.
2. Confirm **`Auto-Avoid Fixtures on Rapids`** is enabled on `[Fixtures]` (and optionally **`Avoid All Setup Fixtures`** on individual operations). Any rapid or cutting move entering the imported stop block's 3D triangle mesh + clearance halo triggers **Rule 6 `FixtureCollision`** immediately!

![Setup Fixtures Tab — Imported L-Corner STL Stop Block Verified Collision-Free](../images/tutorials/31-overhang-safe-milling-and-advanced-cad/04-imported-fixture-collision-clear.png)

---

## 4. Key Parameters & Engineering Takeaways

| Feature | Exact Setting / Control | Why It Matters |
|---|---|---|
| **Overhang Guard** | `Operation Inspector -> [Passes] -> Avoid Model Overhangs` (`avoid_model_overhangs = true`) | Prevents 3-axis / `Indexed 3+1` passes from plunging beneath overhanging lofted blades or underside lips. |
| **Cross-Angle `3+1` Rest** | `Rest Source = From Preceding Operations` + `Tri-Dexel` | Shares live 3D stock across `0° / 120° / 240°` index angles to eliminate redundant air cuts. |
| **Boss Clearing** | `Pocket2D -> [Geometry] -> Outside Selected Bosses (To Stock)` | Inverts selected loop(s) into standing islands and clears surrounding stock with open-air entry. |
| **Face-Anchored Sketch** | `SketchAnchor::PlanarFace` (`Face Centroid` / `Setup WCS Projected`) | Binds 2D sketch plane to a STEP face's `GeometricSignature` so Z height survives `Ctrl+R` CAD revisions. |
| **Multi-Body Isolation** | `Setup Inspector -> [WCS & Post] -> Target Bodies` | Scopes stock bounds, WCS, and 3D machining to specific `BodyId` solids in an assembly STEP file. |
| **Imported 3D Fixture** | `ModelRole::Fixture` + `Setup -> [Fixtures] -> ImportedModel` | Enforces Rule 6 `FixtureCollision` and rapid avoidance against arbitrary STL/STEP jigs without polluting stock size. |

---

## 5. Generate (`Ctrl+G`) & 3D Simulation Verification

1. On **`triple-helix-overhang`**, press **`Ctrl+G`** and run **`Tri-Dexel (Volumetric 3D)`** simulation:
   - Verify **`0 Crashes`**, **`0 Gouges`** (`max_gouge <= 0.001 mm`, `0.000 mm³` gouge volume), and **`0 Shank/Holder Collisions`** across all 9 operations (`0°/120°/240°` adaptive roughing + `0°/60°/120°/180°/240°/300°` waterline ball finishing).
   - Enable the signed **Error Heatmap** to confirm crisp green/in-tolerance coverage across both journals and all three helical blades (`~67.8%` In-Tol, `~5.9%` Part Err Vol leaving only the unreachable axial shroud undercut cavity and the `-X` chuck stub).
2. On **`reach-measure-bosses`**, press **`Ctrl+G`** and run **3D Simulation**:
   - Verify **`0 Crashes`**, **`0 Gouges`**, and **`0 Fixture Collisions`** against the imported `L`-corner STL stop block.
   - Try pressing **`M`** (`Measure`) to inspect the `16.0 mm` twin bore pitch and `30°` angled front-right chamfer face, and toggle **`Reach / Min-R`** on Op 2 (`Ø6 mm` -> `26` amber warnings on the `R1.5` corners & `3.5 mm` slot) vs. Op 3 (`Ø3 mm` -> clean!).

---

## 6. Post-Processing & Troubleshooting

1. Post **`triple-helix-overhang`** with **`linuxcnc_4axis`** (or **`grblhal_4axis`**) to emit indexed `A0`, `A60`, `A120`, `A180`, `A240`, and `A300` blocks with safe clearance-radius retracts between index angles.
2. Post **`reach-measure-bosses`** with **`grbl`** (split by tool: `T1 Ø6 mm` and `T2 Ø3 mm`) or **`grblhal_atc`** (`M6` single file).

### Troubleshooting

- **"Boss clearing cut inside my boss instead of outside it!"** — Check **`Operation Inspector -> [Geometry] -> Pocket Boundary Mode`** and switch it from `Inside Selected Pockets` to **`Outside Selected Bosses (To Stock)`**.
- **"My imported fixture STL inflated the Setup's raw stock box!"** — Open the **Model Inspector** on that STL and change **`Model Role`** from `Part` to **`Fixture`**, or import it via **`Setup -> [Fixtures] -> + Imported 3D Model`** (`chipcutter workholding add-model`), which sets `ModelRole::Fixture` automatically.
- **"After `Ctrl+R` reload, my planar-face sketch turned yellow (`NeedsRepick`)."** — If the referenced STEP face was deleted or split beyond fuzzy tolerance, click **`Re-Pick Anchor Face`** in the Sketch Inspector to bind the sketch to the new face in one click.

---

## 7. Headless CLI Equivalent (`chipcutter`)

```bash
# 1. Overhang-safe Triple-Helix Loft (Indexed 3+1 + Tri-Dexel verification)
chipcutter generate-sample-step /tmp/triple_helix.stl \
  --tutorial triple-helix-overhang \
  --project-out /tmp/triple_helix.chip.toml
chipcutter op edit /tmp/triple_helix.chip.toml \
  --op 0 --passes-json '{"avoid_model_overhangs": true}' --json
chipcutter validate /tmp/triple_helix.chip.toml --json
chipcutter simulate /tmp/triple_helix.chip.toml --engine tri-dexel --json
chipcutter build /tmp/triple_helix.chip.toml -o /tmp/helix_gcode --post linuxcnc_4axis

# 2. Reach/Measure Block, Boss Clearing, Planar-Face Sketch, & Imported Stop Block
chipcutter generate-sample-step /tmp/reach_block.step \
  --tutorial reach-measure-bosses \
  --project-out /tmp/reach_block.chip.toml
chipcutter measure /tmp/reach_block.chip.toml --entities --json
chipcutter reach /tmp/reach_block.chip.toml --tool T1 --json
chipcutter workholding list /tmp/reach_block.chip.toml --json
chipcutter validate /tmp/reach_block.chip.toml --json
chipcutter simulate /tmp/reach_block.chip.toml --engine tri-dexel --json
chipcutter build /tmp/reach_block.chip.toml -o /tmp/reach_gcode --post grbl

# 3. Standalone CLI authoring for target bodies, face-anchored sketch, boss clearing, & imported fixture
chipcutter generate-sample-step /tmp/mb.step \
  --tutorial multi-setup-oriented-stock \
  --project-out /tmp/mb.chip.toml --empty-project
chipcutter setup set-target-bodies /tmp/mb.chip.toml --setup 0 --bodies 0 --json
chipcutter sketch create /tmp/mb.chip.toml \
  --setup 0 --name "Top Face Sketch" --anchor planar-face --face 0 --origin-mode face-centroid --json
chipcutter op add /tmp/mb.chip.toml \
  --setup 0 --strategy pocket-2d --name "Boss Clear" \
  --params-json '{"boundary_mode": "clear_outside_selected_to_stock"}' --json
chipcutter workholding add-model /tmp/mb.chip.toml /tmp/31-step-stop-fixture.stl \
  --name "Corner Stop" --offset -42,-30,-20 --clearance 1.0 --json
```

---

## Next Steps

- Continue to [Tutorial 32: Parametric 2D Sketching, Unit-Aware `.3mf` Meshes, & Cubic-Bézier `.svg` Import](32-parametric-sketching-3mf-svg.md).
- Revisit [Tutorial 14: Associative STEP Revision Reload (`Ctrl+R`)](14-associative-step-reload.md) and [Tutorial 25: In-Viewport Click-to-Measure (`M`) & Reach Heatmap](25-in-viewport-measure-reach-heatmap.md).
