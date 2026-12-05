[<- Back to Tutorials Index](README.md)

# Tutorial 28: Per-Setup Model Orientation, Oriented Stock, & Multi-Setup Carryover

## 1. Goal & What You'll Learn

Real multi-operation CNC jobs rarely leave a part sitting in one rigid pose from start to finish: Op 1 may clamp a saw-cut or slightly skewed blank on **`G54`**, while Op 2 flips that exact same STEP solid `180°` onto **`G55`** to face off the underside hat stock. Mutating a single project-wide model transform breaks multi-setup projects because Op 1 and Op 2 cannot both own the same global orientation.

In this tutorial you will master ChipCutter's Phase 34 **per-Setup orientation and oriented-stock architecture**:

1. **Project-Level Scale vs. Per-Setup Pose (`Setup.model_transform`):** Keep unit conversion, `Model Role` (`Part` vs. `Fixture`), and `Scale` at the project/model level while placing and rotating the part independently on each Setup with zero `CadDocument` cloning.
2. **Interactive 3D Orientation & Placement:** Use the shared `OrientationPanel` controls — **`Lay Flat on Face...`**, **`Align Edge -> +X...`**, **`Align Edge -> +Y...`**, arbitrary axis/angle rotation, Euler `Rx / Ry / Rz`, `Move X / Y / Z`, **`Center XY`**, **`Drop Bottom to Z=0`**, and **`Align Top to Z=0`**.
3. **Tilted & Rotated Raw Stock (`Setup.stock_transform`) + Per-Axis `FixedBox` Alignment:** Clock or tilt raw stock independently in Setup WCS, anchor `StockBoxPoint` WCS to the exact 27-point oriented bounding box (OBB), and observe automatic promotion to volumetric **Tri-Dexel** simulation when X/Y tilt is non-zero.
4. **Zero-Copy Op 1 (`G54`) -> Op 2 (`G55`) Flip Carryover:** Flip the identical STEP solid `180°` in Setup 2, carry over Setup 1's exact remaining Tri-Dexel volume, verify `0 Crashes` and `0 Gouges`, and post verified LinuxCNC/GRBL G-code.

![Multi-Setup Oriented Stock & Body Isolation — Op 2 Flipped Tri-Dexel Carryover](../images/samples/multi-setup-oriented-stock/hero.png)

---

## 2. Prerequisites & Starter Project

Launch the built-in two-setup showcase directly (preconfigured on **Millennium Machines Milo v1.5** in **Aluminum 6061-T6** with a 2-body STEP assembly, `4°`-tilted Op 1 stock, and `180°`-flipped Op 2 carryover):

```bash
chip-gui --sample multi-setup-oriented-stock
```

Or generate a fresh unseeded copy of the multi-body STEP assembly and blank project via the CLI if you want to configure every transform by hand:

```bash
chipcutter generate-sample-step /tmp/multibody.step \
  --tutorial multi-setup-oriented-stock \
  --project-out /tmp/oriented_starter.chip.toml \
  --empty-project
chip-gui /tmp/oriented_starter.chip.toml
```

*(See also [Sample Gallery: Multi-Setup Oriented Stock & Body Isolation](../samples/multi-setup-oriented-stock.md).)*

---

## 3. Step-by-Step GUI Walkthrough

### Step 1 — Separate Project-Level Model Properties from Per-Setup Pose

1. In the left **CAM Browser**, click the imported STEP model under **`Models`** to open the **Model Inspector**.
2. Notice the clean Phase 34 responsibility split:
   - **Model Inspector** owns intrinsic asset properties shared by all Setups: **`Import Units`**, **`Model Role`** (`Part` vs. `Fixture`), and **`Scale`** (`Uniform` or `X / Y / Z` + `Target Size`).
   - If you open a legacy project that still stores rigid rotation/translation on `ModelEntry.transform`, the Model Inspector displays a 1-click migration banner to move that rigid pose onto the active Setup's `Setup.model_transform`.
3. Click **`Setup 1 — Op 1 Tilted Blank & Body 0 (G54)`** in the **CAM Browser** and open **`Setup Inspector -> [WCS & Post]`**.

### Step 2 — Isolate Target Body & Orient the Model for Setup 1

1. Expand **`Target Bodies`** at the top of **`[WCS & Post]`**:
   - The STEP file contains two closed solids (`BodyId(0)` = `70 × 50 × 20 mm` housing block; `BodyId(1)` = `22 × 22 × 12 mm` companion spacer offset along `+X`).
   - Uncheck **`All Part Bodies`** and leave only **`Body 0`** selected so stock bounds, WCS anchors, and gouge checks scope strictly to the housing block. *(We cover multi-body assembly filtering in depth in [Tutorial 31](31-overhang-safe-milling-and-advanced-cad.md).)*
2. Expand **`Model Orientation & Placement (This Setup)`**:
   - Inspect the interactive 3D picking tools:
     - **`Lay Flat on Face...`**: click any planar 3D face in the viewport to rotate the model so that face's outward normal aligns with `-Z` (resting flat on the table/parallels).
     - **`Align Edge -> +X...`** / **`Align Edge -> +Y...`**: click any straight 3D edge to clock the part squarely along machine `X` or `Y` without disturbing Z leveling.
   - Inspect the direct numeric controls: quick **`±90°`** buttons, Euler **`Rx / Ry / Rz`** (`0°, 0°, 15°` in Setup 1), arbitrary **Axis + Angle** rotation, **`Move X / Y / Z`**, and 1-click placement (**`Center XY`**, **`Drop Bottom to Z=0`**, **`Align Top to Z=0`**).
   - Notice the muted hint reminding you that WCS origin anchoring and stock framing automatically track the posed solid — you only need `Move X / Y / Z` when you want an explicit datum offset relative to WCS.

![Setup 1 — Target Bodies (Body 0) & Per-Setup Model Orientation Panel](../images/tutorials/28-per-setup-orientation-oriented-stock/01-setup-model-orientation.png)

### Step 3 — Tilt & Rotate Raw Stock (`Setup.stock_transform`) & Observe OBB WCS

1. Switch to **`Setup Inspector -> [Stock]`** on **Setup 1**.
2. Review how raw stock dimensions are computed in the **local stock frame** before applying `Setup.stock_transform`:
   - In **`Relative Box`** mode, side/top/bottom allowances wrap the posed target body cleanly; in **`Fixed-Size Box Stock`** mode, per-axis **`XY Alignment`** (`Center`, `Front-Left`, or **`Per-Axis`** with independent `Min / Center / Max / OffsetFromMin / OffsetFromMax` per axis) and **`Z Alignment`** (`Top`, `Bottom`, `Center`) let you reserve asymmetric vise or chuck stubs cleanly.
3. Expand **`Stock Orientation & Placement`** (`Setup.stock_transform`):
   - Observe the `4°` Y-tilt and `15°` Z-clocking (`Rx = 0°, Ry = 4°, Rz = 15°`) applied to the raw billet.
   - Notice two automatic behaviors:
     - **27-Point OBB `StockBoxPoint` Anchoring:** WCS origin points (e.g. `Top Center` or `Top Front-Left`) resolve onto the exact **oriented bounding box (OBB)** of the rotated stock rather than a bloated world-axis AABB.
     - **Automatic Tri-Dexel Promotion Banner:** Because `stock_transform` has non-zero X/Y tilt (`|Ry| = 4° > 0`), a 2.5D Z-heightmap cannot represent tilted top/bottom faces accurately. ChipCutter displays an inline notice and automatically promotes simulation to volumetric **Tri-Dexel**!
   - *(Tip: Click **`Reset Stock Orientation & Placement`** anytime to return `Setup.stock_transform` to identity.)*

![Setup 1 — Tilted Oriented Stock, OBB 27-Point WCS, & Body 0 Isolation](../images/tutorials/28-per-setup-orientation-oriented-stock/02-tilted-stock-obb-tridexel.png)

### Step 4 — Review Op 1 Operations on the Tilted Blank

1. In **`Setup 1`**, inspect the two operations:
   - **Op 1 — Face Tilted Blank Top (`Facing`):** Starts at the highest corner of the tilted stock (`Stock Top`) and steps down cleanly to `Model Top`, skimming the wedge-shaped excess off the `4°`-tilted blank.
   - **Op 2 — Clear Body 0 Housing Pocket (`2D Pocket`):** Clears the `42 × 30 × 8 mm` central housing pocket in the freshly faced top deck.

![Setup 1, Op 1 — Face Tilted Blank Top](../images/samples/multi-setup-oriented-stock/setup_01_op_01_face.png)

![Setup 1, Op 1 & Op 2 — Tilted Blank Facing & Housing Pocket Tri-Dexel Simulation](../images/tutorials/28-per-setup-orientation-oriented-stock/03-op1-tilted-facing-pocket.png)

### Step 5 — Independent Op 2 (`G55`) `180°` Flip & Tri-Dexel Carryover

1. Click **`Setup 2 — Op 2 180° Flipped Carryover (G55)`** in the **CAM Browser**.
2. Open **`Setup Inspector -> [WCS & Post]`**:
   - Work Offset is **`G55`**.
   - **`Target Bodies`** again isolates **`Body 0`**.
   - **`Model Orientation & Placement (This Setup)`** applies **`Rx = 180°, Ry = 0°, Rz = 0°`** directly to the **exact same shared `CadDocument`** — no duplicate STEP import and no destructive geometry copy!
3. Open **`Setup Inspector -> [Stock]`**:
   - Confirm **`Stock Source`** / **`Carryover From Setup`** is linked to **`Setup 1 — Op 1 Tilted Blank & Body 0`**.
   - When Setup 2 simulates, ChipCutter transforms Setup 1's exact final Tri-Dexel solid into Setup 2's flipped frame (`T_setup2 * T_setup1^-1`) so **Op 3 — Face Underside Hat Stock** cuts only the actual remaining bottom material (with Setup 1's machined pocket preserved on the underside).

![Setup 2, Op 1 — 180° Flipped Underside Hat Facing with Tri-Dexel Carryover](../images/tutorials/28-per-setup-orientation-oriented-stock/04-op2-flipped-carryover.png)

---

## 4. Key Parameters & Engineering Takeaways

| Control / Field | Where to Find It | Purpose & Safe Practice |
|---|---|---|
| `ModelEntry.transform` (Scale only) | **Model Inspector** | Intrinsic asset scaling (`Uniform` / `X,Y,Z` / `Target Size`) shared across all Setups. Never use for Op 1 vs. Op 2 flips. |
| `Setup.model_transform` | **Setup Inspector -> `[WCS & Post]` -> Model Orientation & Placement (This Setup)** | Rigid SE(3) rotation (`Rx/Ry/Rz` or Axis/Angle) & translation per Setup; supports 1-click face/edge picking (`Lay Flat on Face...`, `Align Edge -> +X...`). |
| `Setup.stock_transform` | **Setup Inspector -> `[Stock]` -> Stock Orientation & Placement** | Rotates/tilts raw stock in Setup WCS; non-zero `Rx`/`Ry` auto-promotes simulation to volumetric **Tri-Dexel**. |
| OBB `StockBoxPoint` WCS | **Setup Inspector -> `[WCS & Post]` -> Origin Mode** | Anchors WCS to exact corners/faces/center of the rotated stock OBB (never a bloated AABB). |
| `FixedBox` Per-Axis Alignment | **Setup Inspector -> `[Stock]` -> Alignment** | Align X, Y, and Z independently (`Center`, `Min`, `Max`, `OffsetFromMin`, `OffsetFromMax`) to leave asymmetric clamping stubs. |
| `Carryover From Setup` | **Setup Inspector -> `[Stock]`** | Passes exact remaining volumetric Tri-Dexel stock from `Setup 1 (G54)` into `Setup 2 (G55)` across arbitrary rigid flips. |

---

## 5. Generate (`Ctrl+G`) & 3D Simulation Verification

1. Press **`Ctrl+G`** to regenerate all operations across both **Setup 1** and **Setup 2** in parallel.
2. Open the bottom **Simulation Timeline** (`Ctrl+Shift+S` or click the **Simulate** status chip) and verify the engine is **`Tri-Dexel (Volumetric 3D)`** (auto-selected because of Setup 1's `4°` stock tilt and Setup 2's volumetric carryover).
3. Scrub through **Setup 1** (`Op 1 Facing` -> `Op 2 Pocket`), then switch to **Setup 2** (`Op 3 Underside Hat Facing`):
   - Verify the **6-rule verifier** reports **`0 Crashes`**, **`0 Gouges`**, and **`0 Fixture Collisions`**.
   - Enable the signed **Error Heatmap** (`±0.05 mm`) to confirm the top deck, pocket walls/floor, and flipped underside all finish inside tolerance.

---

## 6. Post-Processing & Troubleshooting

1. Open **`File -> Export All Setups...`** (or click **`Post Process`** on each Setup individually) to emit separate **`G54`** (`oriented_setup_1.ngc`) and **`G55`** (`oriented_setup_2.ngc`) files for **Milo v1.5 (`linuxcnc`)** or **GRBL (`grbl`)**.
2. Inspect the emitted headers: Setup 1 writes `G54` and Setup 2 writes `G55`, each referenced to its own Setup WCS origin.

### Troubleshooting

- **"Why is my Simulation locked to Tri-Dexel instead of Heightmap?"** — Any Setup with non-zero X or Y stock tilt (`Setup.stock_transform.rotate_deg[0]` or `[1] != 0`) or multi-setup flipped carryover requires volumetric **Tri-Dexel** because a 2.5D heightmap cannot represent sloped top/bottom stock faces or underside pockets.
- **"I rotated the part in Setup 2 and my Setup 1 toolpaths changed!"** — Make sure you edited **`Setup Inspector -> [WCS & Post] -> Model Orientation & Placement (This Setup)`** (which writes `Setup.model_transform`) rather than the legacy project-level transform.
- **"Facing in Setup 1 air-cuts above one corner of my tilted blank."** — That is expected and safe! Facing starts from the highest vertex of the tilted stock OBB (`Stock Top`) so the first pass engages gradually on the high corner without slotting full depth.

---

## 7. Headless CLI Equivalent (`chipcutter`)

Every step above is 100% scriptable from the terminal using `chipcutter setup set-model-pose`, `chipcutter transform-model --setup`, and `chipcutter setup set-stock`:

```bash
# 1. Generate the 2-body STEP assembly & seeded 2-setup project
chipcutter generate-sample-step /tmp/multibody.step \
  --tutorial multi-setup-oriented-stock \
  --project-out /tmp/oriented.chip.toml

# 2. Inspect Setup 1 resolved WCS, stock OBB, & target part bounds
chipcutter setup inspect /tmp/oriented.chip.toml --setup 0 --json

# 3. Adjust per-setup model pose & tilted stock orientation directly via CLI
chipcutter setup set-model-pose /tmp/oriented.chip.toml --setup 0 --rot-z 15 --json
chipcutter setup set-stock /tmp/oriented.chip.toml --setup 0 --rot-y 4 --rot-z 15 --json

# 4. Flip Setup 2 independently 180° around X (zero CAD cloning!)
chipcutter transform-model /tmp/oriented.chip.toml --setup 1 --rot-x 180

# 5. Validate, simulate both setups with Tri-Dexel carryover, and build verified G-code
chipcutter validate /tmp/oriented.chip.toml --json
chipcutter simulate /tmp/oriented.chip.toml --all-setups --engine tri-dexel --json
chipcutter build /tmp/oriented.chip.toml -o /tmp/oriented_gcode --post linuxcnc
```

---

## Next Steps

- Continue to [Tutorial 29: Off-Axis 4th-Axis Rotary Machining & Built-In Rotary Fixtures](29-off-axis-rotary-and-rotary-fixtures.md) to combine per-setup orientation and per-axis `FixedBox` stubs with 4-jaw rotary chucks along `X/A` and `Y/B`.
- See [Tutorial 16: Rotating, Laying Flat, Scaling, & Moving STEP & STL Models](16-model-orientation-positioning.md) for Y-up STL rescue and scaling basics.
- See [Tutorial 17: Tri-Dexel Volumetric Simulation & Quantitative Error-Volume Analysis](17-tridexel-simulation-error-metrics.md) for signed error heatmaps and volume metrics.
