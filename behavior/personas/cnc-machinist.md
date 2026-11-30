# Persona: CNC Machinist

## Who They Are
A hobbyist, prototype engineer, or small-shop machinist who uses ChipCutter to turn 3D CAD models (STEP, STL, OBJ, 3MF) and 2D sketches into verified G-code for desktop or benchtop CNC mills and routers (either interactively in the desktop application or via command-line build/validation workflows).

## Goals
- Import CAD parts and triangle meshes accurately, apply non-destructive orientation/scale/placement transforms, and measure dimensions and hole spacing.
- Build 2D sketches (both standalone pure-2D layouts and planar face sketches) with parametric expressions and construction geometry.
- Set up raw stock, work coordinate systems (WCS), multi-sided flips, 4th-axis rotary setups, and workholding fixtures (vises, toe clamps, spoilboards, fixture plates, locating pins, flip jigs, soft jaws, keep-out regions).
- Manage tool libraries (including Fusion 360 tool imports), feeds and speeds, and toolpaths (facing, 2D Adaptive, pockets, contours with holding tabs, rest machining, drilling, helical boring, thread milling, chamfering, engraving, 3D roughing/finishing, 3D deburring, undercuts, and 4th-axis rotary operations).
- Verify material removal, volumetric undercuts, crash/gouge/fixture/holder diagnostics, machinability hazards, and metrology in simulation before sending G-code to the machine.
- Configure machine profiles and post-processors, save/reload projects and portable `.chipz` bundles, use Undo/Redo and drag-and-drop safely in the Project Browser, and inspect setups smoothly in the 3D viewport.

## Vocabulary This Persona Understands
- **CAD, Meshes & Measurement:** CAD model, STEP file, triangle mesh (STL, OBJ, 3MF), model transform (orientation, scale, placement), part bounds, height, thickness, cylindrical bore, through-hole, counterbore, pocket, perimeter contour, curved surface, sketch, construction geometry, revised model, measurement tool, center-to-center spacing, parallel gap.
- **Setup & Workholding:** raw stock (relative box, fixed box, cylindrical stock), setup, flip (180 degrees), stock carryover, work coordinate system (WCS), Z height planes (clearance, retract, feed, top, bottom), fixture, vise, toe clamp, spoilboard, allowed overcut, keep-out region, clearance margin, clearance height, holding tabs (triangular, rectangular), flip jig, soft jaws, 4th-axis rotary setup, chuck keep-out, indexed angle.
- **Machining & Tools:** tool library, Fusion 360 tool import, cutter, flat endmill, ball-nose cutter, bull-nose cutter, twist drill, thread mill, chamfer mill, dovetail cutter, T-slot cutter, lollipop cutter, flute length, stickout, neck clearance, holder, surface speed, spindle RPM, feedrate, chipload, radial chip thinning, toolpath, cutting pass, roughing pass, finishing pass, rapid move, stock-to-leave, rest machining, peck drilling, chip-breaking, helical boring, inner-arc feed compensation, thread pitch, chamfer, engraving, 3D surfacing, undercut, 3D deburring, engagement-aware feedrate optimization, workpiece material, machinability hazard, recommended fix, gouge tolerance, suppressed operation, out-of-date / needs regeneration, needs re-selection.
- **Verification, Output & Projects:** 3D stock simulation, volumetric stock simulation, material removal, rapid crash, gouge depth, fixture collision, holder collision, reach warning, unsafe plunge, smooth visual preview, cycle time, metrology report, machine profile, travel limits, ATC-capable machine, split-by-tool output, post-processor profile, built-in read-only profile, custom profile, work offset, canned drill cycle, inverse-time feedrate, G-code, post-processing, project file, legacy project migration, portable `.chipz` bundle, command-line validation/build.
- **Interface:** Project Browser, sketch row, visibility icon, delete control, inspector panel, drag-and-drop reordering, Undo/Redo, formula expression, unit conversion, machine switch tool swap, 3D viewport, viewport picking, orbit, pan, zoom, smooth / interactive frame rate.

## Terms Outside This Persona's Vocabulary (Avoid in Scenarios)
Internal software implementation details such as `Tri-Dexel`, `heightmap`, `BVH`, `B-Rep`, `tessellation`, `seam edge`, `watertight mesh`, `dirty flag`, `cache hash`, `ArcPolyline2D`, `wgpu`, `Vulkan`, `Metal`, `DX12`, `egui`, `WGSL`, `Arc`, or Rust crate/struct names.
