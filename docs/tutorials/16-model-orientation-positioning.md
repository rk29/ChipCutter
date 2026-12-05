# Tutorial 16: Rotating, Laying Flat, Scaling, & Moving STEP & STL Models

## 1. Goal & What You'll Learn

Real-world 3D CAD and mesh files rarely arrive oriented the way they sit on your CNC table. An **STL** exported from Blender or a 3D-printing slicer often arrives **Y-up** (lying sideways), offset far from the origin, or scaled to the wrong billet size. A **STEP** sub-assembly exported from mechanical CAD may sit at an arbitrary `30°` assembly angle or require machining on both its top (**Op 1 — `G54`**) and flipped underside (**Op 2 — `G55`**).

ChipCutter provides **complementary, non-destructive workflows**—none of which ever modify your source `.step`, `.stl`, `.obj`, or `.3mf` file on disk. Starting in Phase 34, **per-Setup rigid pose (`Setup.model_transform`)** and **per-Setup stock pose (`Setup.stock_transform`)** let each Setup orient and place both the part and raw blank independently while **Model Inspector** owns project-level **Scale & Target Dimensions** (plus a 1-click **`Migrate Pose to Active Setup`** helper for legacy projects):

| Goal / Scenario | Recommended Tool | Why? |
|---|---|---|
| Orient or **lay a part flat** for a specific Setup (Op 1 vs. Op 2 flip, Y-up STL rescue, arbitrary axis/angle, `Align Edge -> +X / +Y`) | **Setup → `WCS & Post` → `Model Orientation & Placement (This Setup)`** (or **Mesh Import Modal**) | Stores a zero-copy rigid pose on `Setup.model_transform` so Setup 1 (`G54`) and Setup 2 (`G55`) can pose the same model independently without cloning CAD geometry. |
| **Scale** a mesh or STEP model (`0.5×`, `2×`, `×25.4`, `/25.4`, or exact **`Target Size X/Y/Z`**) | **Model Inspector** (`Scale & Target Dimensions`) | Resizes project-wide physical part dimensions across all Setups while preserving exact `f64` B-Rep/mesh accuracy and `Ctrl+R` associative reload. |
| Migrate an older project's model-level rotation/translation into the active Setup | **Model Inspector** → **`Migrate Pose to Active Setup`** | Transfers legacy `ModelEntry.transform` rotation/translation cleanly onto `Setup.model_transform` in one Undoable step. |
| **Tilt, rotate, or offset raw stock** independently (e.g., bandsaw-angled bar stock, mitered blank, per-axis `Fixed-Size Box Stock` alignment) | **Setup → `Stock` → `Stock Orientation & Placement`** (`Setup.stock_transform`) | Supports arbitrary 3D stock orientation with OBB 27-point WCS datums and automatically promotes tilted stock to volumetric **Tri-Dexel** simulation. |
| Machine a **tilted STEP solid** or align WCS directly to B-Rep faces/edges (`G54` / `G55`) | **Setup → `WCS & Post`** (`Z & X`, `XY Plane`, `Flip +Z`, `Clock X 90°`, `Fine Z Rot (°)`) | Aligns the spindle `+Z`, table `+X`, and 27-point stock/model origin directly to B-Rep faces and edges across multi-setup jobs. |

In this tutorial you will learn how to:

1. Orient, lay flat, **uniformly scale to a target stock width**, center in XY, and drop a **Y-up STL mesh** (`16-yup-bracket.stl`) to `Z = 0` using the **Mesh Import Modal**, **Model Inspector** (scale), and **Setup → `WCS & Post` → `Model Orientation & Placement (This Setup)`**.
2. Apply non-destructive per-setup rotation, arbitrary axis/angle, `Align Edge -> +X / +Y`, scaling, and translation to a **STEP B-Rep solid** while keeping exact analytic hole/face picking and **`Ctrl+R` Associative STEP Reload** intact.
3. Orient raw stock independently via **Setup → `Stock` → `Stock Orientation & Placement`** (`Setup.stock_transform`) with per-axis `Fixed-Size Box Stock` alignment, OBB 27-point WCS datums, and automatic **Tri-Dexel** tilt promotion.
4. Align a tilted `30° X / 25° Z` **STEP bracket** (`16-tilted-bracket.step`) using **Setup WCS (`Z & X` / `XY Plane`, `Flip +Z`, `Clock X 90°`, `Fine Z Rot (°)`, & 27-point Origin)** and add a flipped **Setup 2 (`G55`)** for bottom-side facing.
5. Generate (`Ctrl+G`), verify `0 Crashes` in 3D Simulation, post-process, and automate per-setup model & stock poses headlessly with **`chipcutter setup set-model-pose`**, **`chipcutter setup set-stock --rot-*`**, and **`chipcutter transform-model`**.

> [!TIP]
> **Built-In Quick-Launch Showcases:** Inspect finished Phase 34 orientation workflows immediately with `chip-gui --sample yup-stl-rescue` (Y-up STL rescue + scaling) and `chip-gui --sample multi-setup-oriented-stock` (per-setup model poses + tilted oriented stock). For an end-to-end walkthrough of multi-setup poses and rotated OBB stock, see [Tutorial 28 — Per-Setup Model Orientation, Oriented Stock, & Multi-Setup Carryover](28-per-setup-orientation-oriented-stock.md).

---

## 2. Prerequisites & Starter Assets

This tutorial uses two minimal, reproducible starter assets included in [`docs/tutorials/assets/`](assets/):

- **Part A (Y-Up STL Mesh):** [`assets/16-yup-bracket.stl`](assets/16-yup-bracket.stl) — a watertight `60 × 40 × 18 mm` sculpted mounting boss exported **Y-up** (lying sideways as `60 × 18 × 40 mm`) and shifted off-origin (`Z ∈ [-50 .. -10] mm`).
- **Part B & C (Tilted STEP Solid):** [`assets/16-tilted-bracket.step`](assets/16-tilted-bracket.step) — a prismatic `90 × 70 × 20 mm` mounting bracket tilted `30° X / 25° Z` with a center pocket and `Ø6 mm` mounting holes.

Launch ChipCutter directly with either asset, or regenerate them anytime via the CLI:

```bash
# Quick-launch the built-in Y-up STL rescue showcase directly:
chip-gui --sample yup-stl-rescue

# Launch Part A (Y-up STL) in the desktop GUI:
chip-gui docs/tutorials/assets/16-yup-bracket.stl

# Launch Part B/C (Tilted STEP) in the desktop GUI:
chip-gui docs/tutorials/assets/16-tilted-bracket.step
```

---

## 3. Step-by-Step GUI Walkthrough

### Part A — Fixing, Laying Flat, & Scaling a Y-Up STL Mesh

#### Step 1 — Preview Orientation & Scale in the Mesh Import Modal

1. In an empty ChipCutter workspace, open the **`+`** or right-click menu on **`Models`** in the left **CAM Browser** and click **`Import Mesh (.stl / .obj / .3mf)…`** (or open `16-yup-bracket.stl` directly).
2. In the **Import 3D Mesh (STL / OBJ / 3MF)** modal:
   - Confirm **Source Coordinate Units** is set to **`Millimeters (mm)`** (STL files do not store physical units, so always check the size readout to avoid a `25.4×` error).
   - Notice the **Initial Orientation, Scale, & Placement** card right inside the modal: you can click **`Y-Up -> Z-Up (+90° X)`**, adjust **`Scale`**, and check **`Center XY`** + **`Drop Bottom to Z = 0`** to see the upright physical bounding box live *before* clicking **Import 3D Mesh**.
3. To see the full **Model Transform Inspector** workflow, leave **As-Is** selected first and click **`Import 3D Mesh`**.
4. In the CAM Browser, click **`16-yup-bracket.stl`** under **`Models`** (or right-click → **`Inspect / Transform`**) to open the **Model Transform, Orientation, & Scaling** Inspector on the right:

![Sideways Y-up STL imported before orientation showing 60x18x40 mm bounds and negative Z range](../images/tutorials/16-model-orientation-positioning/01-yup-stl-before-transform.png)

Notice two problems immediately visible in the top card:
- **`Size (X × Y × Z)`** reads `60.0×18.0×40.0 mm` (the sculpted dome is facing `+Y` instead of `+Z`).
- **`Z Range`** reads `[-50.0 .. -10.0] mm` (floating off-origin below `Z = 0`).

#### Step 2 — Scale in Model Inspector & Pose Per-Setup (`Model Orientation & Placement (This Setup)`)

1. **Project-Level Scale (`Models → 16-yup-bracket.stl`):** Suppose your aluminum stock blank is `96 × 66 × 32 mm` and you want the finished boss scaled up to **`90.0 mm` wide**:
   - In the **Model Inspector** under **`Scale & Target Dimensions`**, keep **`Lock Uniform Scale`** checked so X, Y, and Z scale proportionally.
   - Click inside **`Target Size X`** and enter **`90.0 mm`** (or set **`Uniform Scale`** to **`1.50×`**). The physical dimensions scale uniformly to `150.0%`.
   - *(Need a quick unit rescue on a mis-exported file? Use the **`×25.4`** or **`/25.4`** preset buttons. If you open an older project that stored rotation/translation on `ModelEntry.transform`, click **`Migrate Pose to Active Setup`** here to move that rigid pose onto the active Setup cleanly.)*
2. **Per-Setup Orientation & Placement (`Setup 1 → WCS & Post → Model Orientation & Placement (This Setup)`):**
   - Select **`Setup 1`** in the left **CAM Browser** and open the **`WCS & Post`** tab.
   - Expand **`Model Orientation & Placement (This Setup)`** (powered by ChipCutter's shared `OrientationPanel`):
     - Click **`Y-Up -> Z-Up (+90° X)`** so the sculpted dome faces `+Z` (`90.0×60.0×27.0 mm`).
     - *(Tip: For arbitrarily tilted parts, use **`Lay Flat on Face…`** to click any flat bottom triangle or planar STEP face and rotate its normal straight to `-Z`, **`Align Edge -> +X…`** / **`Align Edge -> +Y…`** to clock a clicked edge onto a table axis, or enter an **Arbitrary Axis & Angle** or exact **`Rx / Ry / Rz (°)`**!)*
     - Under quick placement, click **`Center XY`** and **`Drop Bottom to Z = 0`** (or fine-tune **`Move X / Y / Z`**). **`Z Range`** now reads **`[0.0 .. 27.0] mm`** centered symmetrically around `X = 0, Y = 0`.
3. **Optional — Orient Raw Stock Independently (`Setup 1 → Stock → Stock Orientation & Placement`):**
   - On **`Setup 1 → Stock`**, **`Fixed-Size Box Stock`** offers independent **per-axis alignment** along `X`, `Y`, and `Z`, and the collapsible **`Stock Orientation & Placement`** card lets you rotate (`Rx/Ry/Rz` or arbitrary axis/angle) or shift the raw blank (`Setup.stock_transform`) without moving the part!
   - When stock is rotated, **`WCS Origin (Stock 27-Pt)`** automatically anchors to the rotated **Oriented Bounding Box (OBB)** corners, edges, and face centers (with live 3D dots), and any non-zero X/Y stock tilt automatically promotes simulation to **volumetric Tri-Dexel** for accurate sloped-blank verification.
4. Confirm **Setup 1** is the **Active Setup** (`Active` badge in the left **CAM Browser**), add a **`3D Adaptive Roughing`** operation (`+ Op… → 3D Adaptive Roughing` in the **top toolbar**, `Ø6 mm` Flat Endmill) and a **`3D Parallel Finishing`** operation (`+ Op… → 3D Parallel Finishing`, `Ø6 mm` Ball Endmill), then press **`Ctrl+G`** to generate and verify:

![Upright 1.5x-scaled STL centered at Z=0 with Model Transform Inspector and verified 3D Adaptive and Parallel toolpaths](../images/tutorials/16-model-orientation-positioning/02-model-transform-inspector.png)

Notice the **`Xf`** badge pill on `16-yup-bracket.stl` in the CAM Browser (indicating project-level scaling) and **`Verified Crash-Free`** in the Simulation bar. Press **`Ctrl+Z`** / **`Ctrl+Y`** at any time—both project-level scale and per-setup model/stock poses participate in full 100-step Undo/Redo!

---

### Part B — Posing & Scaling a STEP Solid Non-Destructively

Every control in **Model Inspector** (project-level scale) and **`Setup → WCS & Post → Model Orientation & Placement (This Setup)`** (per-setup rigid pose) works identically on **STEP B-Rep solids**:

1. Click the STEP model row under **`Models`** to adjust **`Scale & Target Dimensions`** (`Lock Uniform Scale`, `Target Size X/Y/Z`, `×25.4` / `/25.4`), or click **`Migrate Pose to Active Setup`** if inspecting a legacy file with model-level rotation/translation.
2. Select any Setup under **`Setups`** and open **`WCS & Post → Model Orientation & Placement (This Setup)`** to apply per-setup rigid rotation (`Y-Up -> Z-Up`, `±90° X/Y/Z`, **`Lay Flat on Face…`**, **`Align Edge -> +X…`**, **`Align Edge -> +Y…`**, **Arbitrary Axis & Angle**, or exact **`Rx / Ry / Rz (°)`**) and translation (`Center XY`, `Drop Bottom to Z = 0`, `Align Top to Z = 0`, or **`Move X / Y / Z`**). Because `Setup.model_transform` composes zero-copy into the Setup WCS frame, different Setups can hold completely independent poses of the exact same STEP solid!
3. Under **uniform scaling** (with **`Lock Uniform Scale`** checked), ChipCutter transforms all analytic planes, cylinders, cones, circles, and B-Rep loops in exact `f64` math—so drilling `Ø6 mm` holes (or `Ø9 mm` holes after a `1.5×` uniform scale) still picks true cylindrical B-Rep faces and emits `G2`/`G3` arcs!
4. **Associative Reload (`Ctrl+R`) Preservation:** Because project-level `ModelTransform` and per-setup `Setup.model_transform` / `Setup.stock_transform` are persisted in `.chip.toml` (and inside `.chipz` bundles), reloading an edited STEP file from your CAD package (`Ctrl+R`) automatically re-applies your saved scale and per-setup poses before re-matching operations.

> [!NOTE]
> **Non-Uniform Scaling on STEP Solids:** If you uncheck **`Lock Uniform Scale`** on a STEP B-Rep solid to stretch only X or Z, circular cylinders and arcs become elliptical/NURBS surfaces (ChipCutter displays an inline warning banner). Keep **`Lock Uniform Scale`** checked whenever you plan to use 2.5D Drilling or Circular Arc Bore strategies on a STEP part.

---

### Part C — Aligning a Tilted STEP Part via Setup WCS & Multi-Setup Op-2 Flip

When a STEP part is tilted in CAD space—or when you need to flip a part upside down for a second machining operation—use **Setup → WCS & Post** rather than mutating the model between operations.

#### Step 1 — Align Setup 1 (`G54`) to the Tilted Bracket

1. Open [`docs/tutorials/assets/16-tilted-bracket.step`](assets/16-tilted-bracket.step). The `90 × 70 × 20 mm` bracket is tilted `30°` around X and `25°` around Z.
2. In the CAM Browser, select **`Setup 1`** under **`Setups`** and open the **`WCS & Post`** tab.
3. Under **Work Offset & Orientation**:
   - Set **Work Offset** to **`G54 (Offset 1)`**.
   - Switch **Orientation Mode** from `Model XYZ` to **`Z & X`** (or **`XY Plane`**).
   - Click **`Pick Z`** and click the large flat underside face of the bracket (`Face #0`), then check **`Flip Z`** so the blue **`+Z`** spindle arrow points straight up out of the pocketed top face.
   - Click **`Pick X`** and click the long front edge (`Edge #0`) so the red **`+X`** arrow runs cleanly along the vise jaw.
   - *(Need to rotate the part 90° or match an angled fixture plate? Click **`Clock X 90°`** for 90° steps or type any angle into **`Fine Z Rot (°)`**, such as `15°` or `45°`.)*
4. Under **WCS Origin (X0 Y0 Z0)**:
   - Choose **`Stock 27-Pt`** (or **`Model 27-Pt`**) and click the glowing golden **Top Center** anchor dot directly in the 3D viewport (or select `Top Center` in the Inspector).
   - *(Need a fixture shim or edge-finder offset? Use **`Additional Offset X / Y / Z`** right below the origin selector.)*
5. Click **`Align Top`** next to **Setup Name** to snap the 3D camera straight down Setup 1's `+Z` spindle axis.
6. Under **Stock**, set a **`Relative Box`** with `2 mm` side margin, `1.5 mm` top allowance, and `2.0 mm` bottom vise-holding stock ("hat" material to be faced off in Op 2).
7. With **Setup 1** active (`Active` badge in the CAM Browser), use **`+ Op…`** in the **top toolbar** (or the **`Operations`** menu) to add **1. Face Top Stock**, **2. Center Pocket**, and **3. Drill Mounting Holes**, then press **`Ctrl+G`**:

![Tilted STEP bracket aligned via Setup 1 G54 Z and X WCS showing 27-point origin dots and verified top toolpaths](../images/tutorials/16-model-orientation-positioning/03-tilted-step-wcs-align.png)

#### Step 2 — Add Setup 2 (`G55`) Flipped Upside Down for Op-2 Underside Facing

1. Click **`+`** on **`Setups`** (or right-click **`Setups`** → **`+ New Setup`**) in the CAM Browser. ChipCutter automatically assigns **`G55 (Offset 2)`**.
2. In Setup 2's **`WCS & Post`** tab, pick the exact same reference face (`Face #0`) and edge (`Edge #0`), but leave **`Flip Z` unchecked** so Setup 2's **`+Z`** spindle arrow points straight out of the *underside* of the bracket!
3. Set **WCS Origin** to **Stock Top Center** and **Stock** to **`Relative Box`** with `0 mm` side margin and **`2.0 mm` Top Offset** (representing the `2.0 mm` vise-holding hat left over from Setup 1).
4. With **Setup 2** now the **Active Setup** (or click **`Setup 2`** under **`Setups`** in the CAM Browser to activate it), add a **`Facing`** operation (`+ Op… → Facing` in the **top toolbar**, `Ø38 mm` Face Mill) to machine off the underside hat stock cleanly to final thickness.
5. Press **`Ctrl+G`** and click **`Simulate`** in the **top toolbar** to verify Setup 2:

![Setup 2 G55 flipped upside down with live 3D machined stock and revolved face mill verifying Op 2 crash-free](../images/tutorials/16-model-orientation-positioning/04-setup2-flipped-op2.png)

Both **Setup 1 (`G54`)** and **Setup 2 (`G55`)** stay linked to the exact same untouched `16-tilted-bracket.step` file!

---

## 4. Key Parameters Reference

### Model Inspector (`Models → <model>`) & Per-Setup Orientation Panels (`Setup → WCS & Post` / `Stock`)

| Control | Location & Canonical Behavior | Typical Use |
|---|---|---|
| **`Lock Uniform Scale`** / **`Target Size X / Y / Z`** | **Model Inspector** — project-level scale `[s, s, s]` (or unlocked `[sx, sy, sz]`) applied before per-setup pose | Resizing meshes/STEP solids (`0.5×`, `2×`, `×25.4`, `/25.4`) to fit a billet |
| **`Migrate Pose to Active Setup`** | **Model Inspector** — moves legacy `ModelEntry.transform` rotation/translation onto `Setup.model_transform` | Upgrading pre-Phase-34 projects to per-setup poses in 1 click |
| **`Y-Up -> Z-Up (+90° X)`** / **`±90° X / Y / Z`** | **`Setup → WCS & Post → Model Orientation & Placement (This Setup)`** (`Setup.model_transform`) | Fixing Y-up STL/OBJ exports or flipping parts per Setup |
| **`Lay Flat on Face…`** | **`Model Orientation & Placement`** — raycasts any planar STEP face or STL triangle normal → `-Z` + drops bottom to `Z = 0` | Leveling arbitrarily rotated meshes or angled CAD exports in 1 click |
| **`Align Edge -> +X…`** / **`Align Edge -> +Y…`** | **`Model Orientation & Placement`** — rotates around `+Z` so a clicked edge runs parallel to `+X` or `+Y` | Squaring a part edge to vise jaws or fixture plate rails |
| **Arbitrary Axis & Angle** / **`Rx / Ry / Rz (°)`** | **`Model Orientation & Placement`** & **`Stock Orientation & Placement`** — exact `f64` rigid rotation | Fine angular alignment around any 3D axis or Euler angles |
| **`Center XY` / `Drop Bottom to Z = 0` / `Align Top to Z = 0` / `Move X/Y/Z`** | **`Model Orientation & Placement`** (`Setup.model_transform`) | Zeroing or offsetting posed models cleanly inside the active Setup |
| **`Stock Orientation & Placement`** & per-axis **`Fixed-Size Box Stock`** alignment | **`Setup → Stock`** (`Setup.stock_transform`) — independent stock rotation/translation, OBB 27-pt WCS datums, auto **Tri-Dexel** on X/Y tilt | Angled raw bar stock, mitered blanks, or custom blank shifts without moving the model |

### Setup WCS Alignment (`Setup → WCS & Post`)

| Control | Behavior | Typical Use |
|---|---|---|
| **`Model XYZ` / `Z & X` / `XY Plane`** | Defines Setup `+Z` spindle axis and `+X` table axis | Aligning tilted STEP assemblies or arbitrary planar faces |
| **`Flip +Z` / `Flip +X`** | Inverts spindle direction or table X direction `180°` | Flipping a part upside down for **Op 2 (`G55`)** |
| **`Clock X 90°` & `Fine Z Rot (°)`** | Rotates Setup `+X`/`+Y` around `+Z` in `90°` steps plus arbitrary degrees | Aligning long parts along the X table travel or an angled fixture plate |
| **`Stock 27-Pt` / `Model 27-Pt` / `CAD Feature`** | Sets `X0 Y0 Z0` on stock corners/centers, model bounds, or a hole/circle center | Matching your physical touch-probe or edge-finder datum |
| **`Additional Offset (X / Y / Z)`** | Extra shift in WCS coordinates (`mm` / `in` / expressions) | Fixture offsets or spoilboard Z shims |

---

## 5. Generate (`Ctrl+G`) & 3D Simulation Verification

1. Press **`Ctrl+G`** to generate all dirty operations in parallel across the active Setup (or hover any Setup row in the CAM Browser and click its **Generate** icon, or right-click → **`Generate Setup`**).
2. Click **`Simulate`** in the **top toolbar** (or **`Simulate → Run / Refresh Simulation`** in the **top menu bar**)—the compact toolbar progress bar tracks execution and lets you cancel anytime with **`Esc`** (or **`Cancel`**), and **`Diagnostics & Log`** records the wall-clock runtime.
3. In the bottom **`Simulation Timeline`** tab, confirm the green **`Verified Crash-Free`** badge (running ChipCutter's **6-rule** verifier: rapid-into-stock crashes, target B-Rep/mesh gouges `> 0.02 mm`, flute/shank rubs, holder collisions, non-center-cutting plunges, and Rule 6 `FixtureCollision`; setups with X/Y-tilted `Setup.stock_transform` automatically use volumetric **Tri-Dexel** simulation).
4. Toggle **`3D Stock`** and **`3D Cutter`** and scrub the timeline to verify both Setup 1 (`G54`) and Setup 2 (`G55`) clear cleanly.

---

## 6. Post-Processing (`GRBL` & `LinuxCNC`)

1. Switch to the bottom **`G-Code Preview`** tab (or click **`Post`** in the top toolbar).
2. Confirm Setup 1 emits **`G54`** and Setup 2 emits **`G55`** in the header, and that all coordinates sit squarely in the aligned Setup WCS frame (never in the raw tilted or Y-up source coordinates).
3. Export separate G-code programs per Setup (`grbl` splits multi-tool setups automatically; `linuxcnc` and `grblhal_atc` emit single-file `M6` programs).

---

## 7. Headless CLI Equivalent (`chipcutter`)

Every orientation, scaling, per-setup model pose, oriented stock placement, and validation step is scriptable headlessly via **`chipcutter import-mesh`**, **`chipcutter setup set-model-pose`**, **`chipcutter setup set-stock`**, and **`chipcutter transform-model`**:

```bash
# 1. Regenerate both Tutorial 16 starter assets:
chipcutter generate-sample-step /tmp/16-yup-bracket.stl --tutorial 16-orient-stl
chipcutter generate-sample-step /tmp/16-tilted-bracket.step --tutorial 16-orient-step

# 2. Import the Y-up STL directly upright, scaled 1.5x, centered in XY, and resting at Z = 0:
chipcutter import-mesh /tmp/16-yup-bracket.stl \
  -o /tmp/boss_job.chip.toml \
  --mesh-units mm \
  --y-up-to-z-up \
  --scale 1.5 \
  --center-xy \
  --drop-z0

# 3. Apply a per-Setup rigid model pose (Setup.model_transform) via Euler or arbitrary axis/angle:
chipcutter setup set-model-pose /tmp/boss_job.chip.toml \
  --setup setup_1 \
  --rot-x 90 --rot-z 15 \
  --center-xy --drop-z0 --json

# Or rotate around an arbitrary 3D axis (e.g., 25 deg about [1,1,0]) and orient raw stock independently:
chipcutter setup set-model-pose /tmp/boss_job.chip.toml \
  --setup setup_1 --rot-axis 1,1,0 --rot-angle 25 --json
chipcutter setup set-stock /tmp/boss_job.chip.toml \
  --setup setup_1 --rot-z 15 --rot-x 5 --move-z 1.0 --json

# 4. Resize any existing STEP or STL project to an exact finished X width (e.g., 120 mm):
chipcutter transform-model /tmp/boss_job.chip.toml \
  --fit-size-x 120 \
  --center-xy \
  --drop-z0

# 5. Reset a per-Setup model pose or stock transform back to identity:
chipcutter setup set-model-pose /tmp/boss_job.chip.toml --setup setup_1 --reset
chipcutter setup set-stock /tmp/boss_job.chip.toml --setup setup_1 --reset-transform
chipcutter transform-model /tmp/boss_job.chip.toml --reset

# 6. Validate, simulate, and build G-code for the seeded 2-Setup tilted STEP project:
chipcutter generate-sample-step /tmp/16-tilted-bracket.step \
  --tutorial 16-orient-step \
  --project-out /tmp/tilted_2setup.chip.toml
chipcutter validate /tmp/tilted_2setup.chip.toml
chipcutter simulate /tmp/tilted_2setup.chip.toml --setup setup_1
chipcutter simulate /tmp/tilted_2setup.chip.toml --setup setup_2
chipcutter build /tmp/tilted_2setup.chip.toml -o /tmp/tilted_gcode --post linuxcnc
```

---

## Navigation

- **Previous:** [Tutorial 15 — Machine Definitions, Global Tool Library, & Sharing](15-machine-definitions-tool-sets.md)
- **Next:** [Tutorial 17 — Tri-Dexel Volumetric Simulation & Quantitative Error-Volume Analysis](17-tridexel-simulation-error-metrics.md)
- **Index:** [All Tutorials](README.md)
