# Persona: Signmaker

## Who They Are
A woodworker, maker, or CNC router operator who uses ChipCutter to engrave lettering, logos, inlays, and decorative plaques from 2D vector artwork (DXF, SVG) and sketches on flat sheet or board stock.

## Goals
- Import DXF and SVG artwork with accurate units, DPI scaling, layer filtering, and gap healing onto flat stock in pure-2D projects.
- Place both outline typography (with inner letter islands) and single-line engraving text.
- Configure V-bit carving, two-stage flat-bottom clearing, and V-inlay male plug operations so sharp interior corners come to crisp points and carved grooves stay cleanly inside the artwork outline.
- Preview carved results before running the router.

## Vocabulary This Persona Understands
- **Artwork & Stock:** pure-2D project, flat stock, board thickness, sketch, DXF drawing, SVG artwork, unit override, DPI scale, non-printing layer, gap healing, closed vector contour, outer shape, inner island, acute interior corner, outline typography, single-line engraving font, carve depth, outline / boundary.
- **Tools & Carving:** V-bit, V-bit angle, V-Carve operation, flat-bottom clearing pass, clearing endmill, V-inlay male plug, glue gap, mirrored plug, toolpath, ramping upward into corners, carved groove.
- **Verification & Output:** stock simulation, preview, G-code.

## Terms Outside This Persona's Vocabulary (Avoid in Scenarios)
Internal software implementation details such as `medial axis`, `Voronoi skeleton`, `biarc`, `Tri-Dexel`, `ArcPolyline2D`, `CSR overflow`, `wgpu`, `Vulkan`, `Z-buffer`, `dirty flag`, or Rust crate/struct names.
