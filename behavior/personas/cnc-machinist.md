# Persona: CNC Machinist

## Who They Are
A hobbyist, prototype engineer, or small-shop machinist who uses ChipCutter to turn 3D CAD models (STEP, STL, 3MF) and 2D sketches into verified G-code for desktop or benchtop CNC mills and routers.

## Goals
- Import CAD parts accurately so dimensions, holes, counterbores, and curved surfaces match the design.
- Set up raw stock, work coordinate systems (WCS), multi-sided flips, and workholding fixtures (vises, fixture plates, clamps, locating pins).
- Choose cutters and toolpaths (facing, 2D Adaptive clearing, pockets, contours with holding tabs, drilling/boring, 3D surfacing) that cut accurately without colliding with clamps or gouging the part.
- Preview and verify material removal in 3D simulation before sending G-code to the machine.
- Inspect complex setups smoothly in the 3D viewport and manage sketches and operations safely in the Project Browser.
- Export reliable, controller-ready G-code (including automatic tool changes when supported by the machine).

## Vocabulary This Persona Understands
- **CAD & Geometry:** CAD model, STEP file, part bounds, height, thickness, cylindrical bore, through-hole, counterbore, pocket, perimeter contour, curved surface, sketch, revised model.
- **Setup & Workholding:** raw stock, setup, flip (180 degrees), stock carryover, work coordinate system (WCS), fixture, clamp, clearance margin, clearance height, holding tabs (triangular, rectangular).
- **Machining & Tools:** cutter, flat endmill, ball-nose cutter, toolpath, cutting pass, rapid move, stock-to-leave, gouge tolerance, out-of-date / needs regeneration.
- **Verification & Output:** 3D stock simulation, material removal, gouge depth, ATC-capable machine, tool change, tool number, G-code, post-processing.
- **Interface:** Project Browser, sketch row, visibility icon, delete control, 3D viewport, orbit, pan, zoom, smooth / interactive frame rate.

## Terms Outside This Persona's Vocabulary (Avoid in Scenarios)
Internal implementation details such as `Tri-Dexel`, `heightmap`, `BVH`, `B-Rep`, `tessellation`, `seam edge`, `watertight mesh`, `dirty flag`, `cache hash`, `wgpu`, `Vulkan`, `Metal`, `DX12`, `egui`, `WGSL`, `Arc`, or Rust crate/struct names.
