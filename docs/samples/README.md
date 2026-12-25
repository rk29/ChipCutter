# ChipCutter Sample Projects Gallery

Browse every built-in sample project included in **ChipCutter**. Click any thumbnail or title to open its full-resolution showcase page with geometry/toolpath explanations and—for multi-setup and multi-operation samples—progressive simulation screenshots captured at the exact moment **each Setup and Operation completes**.

> [!TIP]
> You can launch any sample directly from the desktop **Welcome / Sample Projects Gallery** (`File -> Sample Projects Gallery...`) or from your terminal with:
> ```bash
> chip-gui --sample <slug>
> ```
> Inspect any operation's live 3D cutting-area or rotary boundary preview on the Operation Inspector's **`[Geometry]`** tab, and configure simulation engine (`Heightmap` / `Tri-Dexel`), resolution, compute backend (`Auto` / `GPU` / `CPU`), and smooth **Mesh Skinning** under **`Settings → Simulation`** (`Ctrl+,` or the Simulation Timeline status chip).

---

## 3D STEP Solids

| Preview | Sample & Overview | Setups / Ops | Launch Flag |
|---|---|---|---|
| [![CAM Torture Block](../images/samples/cam-torture/thumb.png)](cam-torture.md) | [**CAM Torture Block**](cam-torture.md)<br>Full-featured 3D STEP benchmark exercising Facing, Pockets + Islands, Open Shoulder, Helical Counterbore, 4x Peck Drills, Outer Profile + Tabs, and 45° Edge Chamfer. | 1 Setup · 8 Ops | `--sample cam-torture` |
| [![Threaded Manifold Block](../images/samples/thread-mill/thumb.png)](thread-mill.md) | [**Threaded Manifold Block (Helical Thread Milling)**](thread-mill.md)<br>`80 × 60 × 20 mm` aluminum manifold showcasing Facing, boss deck clearing, helical pilot boring, internal `M8 × 1.25` & `1/4-20 UNC` threads, and external `M12 × 1.75` boss threading with Tri-Dexel undercut verification. | 1 Setup · 6 Ops | `--sample thread-mill` |
| [![2D Adaptive + Rest](../images/samples/adaptive-rest/thumb.png)](adaptive-rest.md) | [**2D Adaptive Clearing + Rest Machining**](adaptive-rest.md)<br>High-efficiency constant-engagement Ø10 mm trochoidal Adaptive roughing followed by Ø3 mm Rest Machining corner cleanup and Ø6 mm air-entry shoulder clearing. | 1 Setup · 5 Ops | `--sample adaptive-rest` |
| [![Feed-Optimized Adaptive Pocket](../images/samples/feed-opt-pocket/thumb.png)](feed-opt-pocket.md) | [**Feed-Optimized Adaptive Pocket (Engagement Telemetry)**](feed-opt-pocket.md)<br>Sharp-corner island pocket with Engagement-Aware Feed Optimization (corner lookahead deceleration, internal-arc centerline scaling, radial chip-thinning boost, and timeline telemetry). | 1 Setup · 2 Ops | `--sample feed-opt-pocket` |
| [![Prismatic Multi-Feature Bracket](../images/samples/multi-feature/thumb.png)](multi-feature.md) | [**Prismatic Multi-Feature Bracket**](multi-feature.md)<br>Clean starter 3D STEP bracket demonstrating planar face pocketing and 4x Ø6 mm mounting hole drilling. | 1 Setup · 2 Ops | `--sample multi-feature` |
| [![30°-Tilted WCS Alignment Bracket](../images/samples/tilted-bracket/thumb.png)](tilted-bracket.md) | [**30°-Tilted WCS Alignment Bracket**](tilted-bracket.md)<br>Unseeded STEP bracket tilted `30° X / 25° Z` for practicing SE(3) Setup WCS face/edge alignment and tight 27-point stock framing. | 1 Setup · Sandbox | `--sample tilted-bracket` |
| [![Associative CAD Revision v1](../images/samples/revision-v1/thumb.png)](revision-v1.md) | [**Associative CAD Revision Reload (v1)**](revision-v1.md)<br>Baseline Revision v1 STEP bracket seeded with 6 operations (Facing, Blind Pocket, Helical Bore, 2x Mounting Holes, Front Chamfer) prior to CAD revision reload. | 1 Setup · 6 Ops | `--sample revision-v1` |
| [![Associative CAD Revision v2](../images/samples/revision-v2/thumb.png)](revision-v2.md) | [**Associative CAD Revision Reload (v2)**](revision-v2.md)<br>Revision v2 reload showing fuzzy `GeometricSignature` re-binding of resized/shifted features plus 1-click `NeedsRepick` orphan detection on the deleted hole. | 1 Setup · 6 Ops (1 Repick) | `--sample revision-v2` |
| [![CNC Mounting Plate](../images/samples/sample-plate/thumb.png)](sample-plate.md) | [**CNC Mounting Plate (Blank STEP Sandbox)**](sample-plate.md)<br>Clean unseeded machined STEP mounting plate for practicing interactive 3D face, closed loop, and cylindrical hole picking from scratch. | 1 Setup · Sandbox | `--sample sample-plate` |
| [![Reach / Measure Block & Imported Stop Fixture](../images/samples/reach-measure-bosses/thumb.png)](reach-measure-bosses.md) | [**Reach / Measure Block, Boss Clearing & Imported Stop Fixture**](reach-measure-bosses.md)<br>`90 × 65 × 22 mm` Acetal STEP block on **Makera Z1** combining `ClearOutsideSelectedToStock` boss clearing, tight `R1.5 mm` corners & `3.5 mm` slot for `Reach / Min-R`, `SketchAnchor::PlanarFace` associative sketch, twin bores for `Measure (M)`, and a preloaded `FixtureKind::ImportedModel` STL stop block. | 1 Setup · 5 Ops | `--sample reach-measure-bosses` |
| [![Nested Plywood Gusset & Rib Sheet](../images/samples/sheet-nesting-shared-tabs/thumb.png)](sheet-nesting-shared-tabs.md) | [**Nested Plywood Gusset & Rib Sheet (Shared Holding Tabs)**](sheet-nesting-shared-tabs.md)<br>`220 × 106 × 12 mm` Baltic Birch plywood sheet nesting `2×` asymmetric L-gussets + `3×` tapered ribs with `GrainParallel0Or180` grain lock (`52.6%` utilization), 10× mounting holes, gusset lightening pockets, and `7` cyan shared holding-tab bridges. | 1 Setup · 3 Ops | `--sample sheet-nesting-shared-tabs` |
| [![Left/Right Mirrored Bracket Pair](../images/samples/mirrored-pair-brackets/thumb.png)](mirrored-pair-brackets.md) | [**Left/Right Mirrored Bracket Pair**](mirrored-pair-brackets.md)<br>Handed `64 × 48 × 12 mm` 6061-T6 aluminum mounting bracket mirrored across the `YZ` plane (`x = -3.5 mm`) into an opposite-handed L/R pair with Facing, mirrored B-Rep pocketing, 4× drilling, and a shared holding bridge across the `7 mm` spine channel. | 1 Setup · 4 Ops | `--sample mirrored-pair-brackets` |
| [![Multi-Up Batch Plate (3x2 Rectangular Array)](../images/samples/batch-rectangular-array/thumb.png)](batch-rectangular-array.md) | [**Multi-Up Batch Plate (`3×2` Rectangular Array)**](batch-rectangular-array.md)<br>Six-up `3 × 2` batch array of `44 × 32 × 10 mm` R4-filleted 6061-T6 clamp plates on `51 × 39 mm` pitch (`7 mm` cutter channels) with Facing, 6× center pockets, 12× mounting holes, and `7` shared holding bridges linking rows and columns. | 1 Setup · 4 Ops | `--sample batch-rectangular-array` |
| [![Radial Clamp Lugs (6x Polar Array)](../images/samples/polar-radial-array/thumb.png)](polar-radial-array.md) | [**Radial Clamp Lugs (`6×` Polar Array)**](polar-radial-array.md)<br>Six tapered 6061-T6 radial clamp lugs arrayed at `60°` increments (`rotate_instances = true`) around `(0, 0)` with Facing, `Ø88 mm` bolt-circle drilling, and tabbed outer silhouette profiling. | 1 Setup · 3 Ops | `--sample polar-radial-array` |
| [![Vertical-Face Bar Rounding & Open Step](../images/samples/vertical-wall-bar-rounding/thumb.png)](vertical-wall-bar-rounding.md) | [**Vertical-Face Bar Rounding & Open Step**](vertical-wall-bar-rounding.md)<br>`80 × 30 × 14 mm` 6061-T6 stepped rounded-end bar machined from rectangular bar stock by picking ONLY single vertical faces: `2D Adaptive` rounds the `R15 mm` convex cylindrical nose with zero corner cusps and `2D Pocket` clears the `-X` planar step shoulder from free air. | 1 Setup · 2 Ops | `--sample vertical-wall-bar-rounding` |

---

## Workholding & Multi-Setup Stock Carryover

| Preview | Sample & Overview | Setups / Ops | Launch Flag |
|---|---|---|---|
| [![Two-Sided Vise & Soft-Jaw Bracket](../images/samples/two-sided-vise/thumb.png)](two-sided-vise.md) | [**Two-Sided Vise & Soft-Jaw Bracket (`G54` -> `G55`)**](two-sided-vise.md)<br>Two-sided aluminum bracket showcasing Setup 1 vise + parallels + toe clamps with automatic rapid-lift avoidance and Setup 2 `180°` flip Tri-Dexel stock carryover in stepped soft jaws. | 2 Setups · 4 Ops | `--sample two-sided-vise` |
| [![Flip-Jig Dowel Pins & Auto Soft-Jaw Setup](../images/samples/flip-jig-softjaws/thumb.png)](flip-jig-softjaws.md) | [**Flip-Jig Dowel Pins & Auto Soft-Jaw Setup (`G54`–`G56`)**](flip-jig-softjaws.md)<br>Contour plate on an MDF Spoilboard with `TwoOnAxis` Flip-Jig registration pins (+5 mm poka-yoke), `180°` flipped Setup 2 carryover with `CylinderKeepOut` pins, and Setup 3 generated Auto Soft-Jaw machining. | 3 Setups · 8 Ops | `--sample flip-jig-softjaws` |
| [![Modular Fixture Plate & Dowel-Pin Flip](../images/samples/fixture-plate-dowel-flip/thumb.png)](fixture-plate-dowel-flip.md) | [**Modular Fixture Plate & Dowel-Pin Flip (`G54`–`G55`)**](fixture-plate-dowel-flip.md)<br>Rough-stock 3-setup SMW `20 mm` fixture-plate workflow: Vise Dowel-Prep at exact `N × 20 mm` pitch, Op-1 Plate with probed `Pin 1 @ Plate Top` WCS + localized facing + perimeter tabs, and `180°` flipped Op-2 Tri-Dexel carryover. | 3 Setups · 4 Ops | `--sample fixture-plate-dowel-flip` |
| [![Clamp & Boss Keep-Out Plate](../images/samples/keepout-clamps/thumb.png)](keepout-clamps.md) | [**Clamp & Boss Keep-Out Plate (Avoid / Keep-Out Regions)**](keepout-clamps.md)<br>`100 × 70 × 18 mm` filleted plate on an MDF Spoilboard with two overhanging `ToeClamp`s and a sketched central boss bundled into a reusable `SharedAvoidRegion` across Facing, 3D Adaptive (`Model Bounds`), and 3D Parallel, plus `Avoid All Fixtures` outer Contour. | 1 Setup · 4 Ops | `--sample keepout-clamps` |
| [![Multi-Setup Oriented Stock & Body Isolation](../images/samples/multi-setup-oriented-stock/thumb.png)](multi-setup-oriented-stock.md) | [**Multi-Setup Oriented Stock & Body Isolation (`Milo v1.5`, `G54` -> `G55`)**](multi-setup-oriented-stock.md)<br>Two-body STEP assembly isolating `BodyId(0)` with independent Op 1 / Op 2 `Setup.model_transform`, `4°`-tilted `Setup.stock_transform` (auto Tri-Dexel + OBB WCS), and `G54` -> `G55` volumetric carryover. | 2 Setups · 3 Ops | `--sample multi-setup-oriented-stock` |

---

## Undercuts & 3D Edge Deburring

| Preview | Sample & Overview | Setups / Ops | Launch Flag |
|---|---|---|---|
| [![Undercut & 3D Deburr Block](../images/samples/undercut-deburr/thumb.png)](undercut-deburr.md) | [**Undercut & 3D Deburr Block (T-Slot, Dovetail, Lollipop)**](undercut-deburr.md)<br>`100 × 80 × 28 mm` aluminum block exercising Facing, Pre-Slot Throats, DIN 650 M8 T-Slot, `60°` Dovetail guideway, Lollipop 3D overhang undercut, and 3D Edge Deburr & Back-Chamfer in Tri-Dexel. | 1 Setup · 6 Ops | `--sample undercut-deburr` |
| [![3D Curved Arch & Underside Deburring](../images/samples/curved-deburr-3d/thumb.png)](curved-deburr-3d.md) | [**3D Curved Arch & Underside Deburring (3 Cutters)**](curved-deburr-3d.md)<br>Non-planar curved arch & overhang part exercising `Deburr3D` across ChamferMill (`FlatBvh` inside-corner wall trimming), BallEndmill curved arch rims, and Lollipop underside back-chamfering. | 1 Setup · 6 Ops | `--sample curved-deburr-3d` |
| [![External 60° Dovetail Rail & Blind Keyway](../images/samples/dovetail-rail-keyway/thumb.png)](dovetail-rail-keyway.md) | [**External 60° Dovetail Rail & Blind Entry-Bore Keyway**](dovetail-rail-keyway.md)<br>`90 × 50 × 22 mm` slide block sequencing Facing, `Ø8 mm` Entry Bore, blind Keyway via `EntryBoreCenter`, and dual-flank External `60°` Dovetail Rail milling in Tri-Dexel mode. | 1 Setup · 4 Ops | `--sample dovetail-rail-keyway` |

---

## 3D Meshes (`STL` / `OBJ` / `3MF`)

| Preview | Sample & Overview | Setups / Ops | Launch Flag |
|---|---|---|---|
| [![Sculpted Dome STL](../images/samples/mesh-dome/thumb.png)](mesh-dome.md) | [**Sculpted Dome (Watertight STL Mesh)**](mesh-dome.md)<br>R25 mm hemisphere seated on a `70 × 70 × 8 mm` pedestal machined with 3D Adaptive Roughing, 3D Waterline Semi-Finish, and Ø3 mm 3D Pencil Fillet Cleanup. | 1 Setup · 3 Ops | `--sample mesh-dome` |
| [![Relief Wave OBJ](../images/samples/mesh-wave/thumb.png)](mesh-wave.md) | [**Relief Wave (OBJ Mesh Finishing)**](mesh-wave.md)<br>`80 × 60 × 15 mm` sculpted sinusoidal relief showcasing 3D Adaptive Roughing, 45° 3D Parallel Raster Finishing, and 3D Constant-Scallop Finishing. | 1 Setup · 3 Ops | `--sample mesh-wave` |
| [![Sculpted Mount Bracket 3MF](../images/samples/mesh-3mf-bracket/thumb.png)](mesh-3mf-bracket.md) | [**Sculpted Mount Bracket (Unit-Aware 3MF Mesh)**](mesh-3mf-bracket.md)<br>`80 × 56 × 20 mm` watertight millimeter `.3mf` sculpted mounting bracket machined with 3D Adaptive Roughing and 3D Constant-Scallop Finishing. | 1 Setup · 2 Ops | `--sample mesh-3mf-bracket` |
| [![Y-Up STL Orientation & 1.5x Scale Rescue](../images/samples/yup-stl-rescue/thumb.png)](yup-stl-rescue.md) | [**Y-Up STL Orientation & `1.5×` Scale Rescue**](yup-stl-rescue.md)<br>One-click Y-Up STL rescue separating project-level uniform `1.5×` scale (`ModelEntry.transform`) from per-setup rigid `Y-Up -> Z-Up` placement (`Setup.model_transform`) with 3D Adaptive + Parallel finishing. | 1 Setup · 2 Ops | `--sample yup-stl-rescue` |
| [![Prismatic STL Bracket (2.5D Feature Extraction)](../images/samples/stl-prismatic-25d/thumb.png)](stl-prismatic-25d.md) | [**Prismatic STL Bracket (2.5D Feature Extraction)**](stl-prismatic-25d.md)<br>Watertight `96 × 60 × 14 mm` binary `.stl` rounded-end mounting bracket (zero STEP bodies) automatically segmented into flat Z-planes, `2× Ø6 mm` & `Ø12 mm` internal holes, and an exact `R30 mm` arc-preserving outer silhouette for Facing, 2D Adaptive, Drilling, Helical Boring, and tabbed Contouring. | 1 Setup · 5 Ops | `--sample stl-prismatic-25d` |

---

## 4th-Axis Rotary (`A`-Axis)

| Preview | Sample & Overview | Setups / Ops | Launch Flag |
|---|---|---|---|
| [![Rotary Indexed Shaft](../images/samples/rotary-shaft/thumb.png)](rotary-shaft.md) | [**Rotary Indexed Shaft (4th-Axis A)**](rotary-shaft.md)<br>`Ø40 × 80 mm` shaft combining continuous `Z+X+A` rotary spiral surfacing over a collar & 3-lobe cam with 4-sided Indexed `3+1` wrenching flats (`0°/90°/180°/270°`). | 1 Setup · 5 Ops | `--sample rotary-shaft` |
| [![Wrapped Rotary Engraving](../images/samples/rotary-wrap/thumb.png)](rotary-wrap.md) | [**Wrapped Rotary Engraving (`Z+X+A`)**](rotary-wrap.md)<br>Wraps bold TrueType `"CHIP"` V-Carving and a rounded circumferential flute onto a `Ø40 × 80 mm` cylindrical blank for `G93` 4-axis or swapped-axis GRBL rotaries. | 1 Setup · 2 Ops | `--sample rotary-wrap` |
| [![Simultaneous 4-Axis Helical Flute](../images/samples/rotary-4axis/thumb.png)](rotary-4axis.md) | [**Simultaneous 4-Axis Helical Flute (`X+Y+Z+A`)**](rotary-4axis.md)<br>`Ø40 × 80 mm` 3-start helical flute shaft machined with simultaneous `X+Y+Z+A` off-centerline auto-tilted roughing and finishing (`G93` inverse-time feed). | 1 Setup · 2 Ops | `--sample rotary-4axis` |
| [![Indexed 4-Sided Bar](../images/samples/indexed-model-bounds/thumb.png)](indexed-model-bounds.md) | [**Indexed 4-Sided Bar (Model Bounds & Auto-Rotate `3+1`)**](indexed-model-bounds.md)<br>`70 × 30 × 30 mm` 4-sided sculpted STEP bar in `FixedBox` (`CenterZ`) stock on the `A`-axis, showcasing signed `Model Bounds` per-side offsets (`-X/+X/-Y/+Y`) and automatic upright viewport rotation across `0° / 90° / 180° / 270°`. | 1 Setup · 4 Ops | `--sample indexed-model-bounds` |
| [![Eccentric Crankshaft & 4th-Axis Rotary Fixture](../images/samples/rotary-crankshaft-fixture/thumb.png)](rotary-crankshaft-fixture.md) | [**Eccentric Crankshaft & 4th-Axis Rotary Fixture (`Carvera Air`)**](rotary-crankshaft-fixture.md)<br>Off-axis eccentric crankshaft in `80 × 40 × 40 mm` Epoxy Tooling Board box stock with `-X` chuck stub, built-in `CarveraAir4thAxis` 4-jaw chuck + tailstock, `Auto (Derived)` presets, `HelicalFlowline` under-axis finishing (`89.3%` In-Tol), and Tri-Dexel stub metrology. | 1 Setup · 2 Ops | `--sample rotary-crankshaft-fixture` |
| [![4th-Axis B-Axis Rotary Fixture](../images/samples/rotary-b-axis-fixture/thumb.png)](rotary-b-axis-fixture.md) | [**4th-Axis `B`-Axis Rotary Fixture (`Makera Z1`, `Y`-Axis)**](rotary-b-axis-fixture.md)<br>Dedicated `Y`-axis (`B`-axis) rotary showcase on **Makera Z1** in Machinable Wax using `Setup.model_transform` (`+90° Z`), `MakeraZ14thAxis` 4-jaw fixture + tailstock, 4-sided indexed wrench flats (`B0°/90°/180°/270°`), `Auto (Derived)` presets, and `B`-word G-code emission. | 1 Setup · 5 Ops | `--sample rotary-b-axis-fixture` |
| [![Triple-Helix Overhang Loft](../images/samples/triple-helix-overhang/thumb.png)](triple-helix-overhang.md) | [**Triple-Helix Overhang Loft (`Indexed 3+1` & Overhang Guard)**](triple-helix-overhang.md)<br>`Ø36 × 56 mm` 3-blade twisted overhanging loft + axial shroud undercut machined with `avoid_model_overhangs = true`, holder/shank clearance, cross-angle `Indexed 3+1` (`0° / 120° / 240°`) Tri-Dexel carryover roughing, and 6-index (`0°..300°`) `Waterline3D` ball finishing. | 1 Setup · 9 Ops | `--sample triple-helix-overhang` |

---

## Pure-2D & DXF / SVG Vector Jobs

| Preview | Sample & Overview | Setups / Ops | Launch Flag |
|---|---|---|---|
| [![Pure-2D Router Front Panel](../images/samples/pure-2d/thumb.png)](pure-2d.md) | [**Pure-2D CNC Router Front Panel (`.dxf`)**](pure-2d.md)<br>Zero-STEP sheet-stock electronics faceplate imported directly from AutoCAD DXF with mounting holes, bossed display pocket, vent slot cutout, and perimeter tabs. | 1 Setup · 4 Ops | `--sample pure-2d` |
| [![Pure-2D SVG Badge Sign](../images/samples/svg-badge/thumb.png)](svg-badge.md) | [**Pure-2D SVG Badge Sign (`96 DPI` Bézier Biarcs)**](svg-badge.md)<br>Zero-STEP badge imported directly from `96 DPI` cubic Bézier `.svg` with nested counter-islands, annular Pocket, V-Carve accents, and outer Contour + Tabs emitting true `G2`/`G3` arcs. | 1 Setup · 3 Ops | `--sample svg-badge` |
| [![Aluminum 6063-T5 Deep Helical Bore & Bar Trim](../images/samples/aluminum-6063-deep-bore/thumb.png)](aluminum-6063-deep-bore.md) | [**Aluminum 6063-T5 Deep Helical Bore & Bar Trim (`Carvera Air`)**](aluminum-6063-deep-bore.md)<br>Pure-2D `20 × 20 × 125 mm` 6063-T5 extrusion bar trim + deep `Ø5 × 20 mm` helical through-bore with preferred 1FL O-flute, exact + `Auto (Derived)` presets, inner-arc feed comp, chip-clear retract, and `0` critical Machinability Advisor alerts. | 1 Setup · 2 Ops | `--sample aluminum-6063-deep-bore` |

---

## V-Carve & CAM Typography

| Preview | Sample & Overview | Setups / Ops | Launch Flag |
|---|---|---|---|
| [![V-Carve Sign & Male Inlay](../images/samples/vcarve/thumb.png)](vcarve.md) | [**V-Carve Sign & Mated Male V-Inlay**](vcarve.md)<br>Two-setup hardwood plaque pairing Setup 1 (`G54`) two-stage Flat + 60° V-Bit sign carving and perimeter cutout with Setup 2 (`G55`) mirrored Male V-Inlay plug generation. | 2 Setups · 4 Ops | `--sample vcarve` |
| [![Engraved Nameplate](../images/samples/nameplate/thumb.png)](nameplate.md) | [**Engraved Nameplate (TrueType + Hershey)**](nameplate.md)<br>Parametric R10 filleted plate featuring a 6x Flange Bolt Circle, Ø22 mm gauge window, TrueType outline `"CHIP"` pocketing, 1-pass Hershey serial engraving, and outer tabs. | 1 Setup · 5 Ops | `--sample nameplate` |

---

## Regenerating Gallery Screenshots

Every full-resolution screenshot, `480 px` thumbnail, and per-operation completion capture under `docs/images/samples/` is generated deterministically from the built-in sample loaders:

```bash
./scripts/capture_sample_gallery.sh
```

See also the step-by-step [**ChipCutter Tutorials (`00`–`35`)**](../tutorials/README.md) if you want to build each strategy from scratch.
