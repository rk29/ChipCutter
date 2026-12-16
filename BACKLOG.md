[Roadmap](specs/10-roadmap.md) | [Planning Instructions](PLANNING.md)

# ChipCutter Backlog

ChipCutter's unscheduled backlog captures candidate capabilities for future phases—bringing pro-grade CAM capabilities to hobby and benchtop machinists without commercial CAM complexity or licensing cost.

1. **Large-Scale STEP & Assembly Performance (Deferred STEP Optimization Phases):**
   - **1.1 Adaptive / Progressive STEP Tessellation & Local Binary Cache:** Scale viewport tessellation chord tolerance adaptively with model bounding box—or display a fast coarse preview immediately while refining to `0.02 mm` in the background—and persist a content-addressed local binary `CadDocument` cache keyed by `(SHA-256, chord_tol, cache_version)` so reopening projects with large STEP assemblies skips STEP parsing and tessellation entirely.
   - **1.2 High-Throughput Parallel / Streaming STEP Part 21 Parsing:** Eliminate the single-threaded `nom` full-AST + `serde` + SipHash + `table.dummy` debug-formatting bottleneck inside `step-p21` / `monstertruck-io` on 50–400 MB STEP assemblies via a streaming/chunk-parallel Part 21 entity parser (upstreamed or maintained behind `CadKernel`) and/or an alternative high-throughput STEP backend.
2. **Guided Operation Setup & Reusable Machining Recipes:**
   - **2.1 Guided Operation Setup Mode (Automatic Feature Recognition):** Interactive workflow inspecting imported STEP/mesh/sketch geometry against the active Setup WCS, stock, and target machine's tool library to automatically recognize machinable features and propose a sequenced operation plan—**Facing**, **2D Adaptive / Pocket**, **Drill vs. Helical Bore / Thread Mill**, **2D Contour + Tabs**, **Edge Chamfer**, and **3D Roughing/Finishing**—letting the machinist review, tweak, accept, or skip each step.
   - **2.2 Reusable Operation Templates & Recipes:** Save proven multi-op patterns (e.g., *"6061-T6 Pocket + Finish + Chamfer"* or *"M6 Counterbored Hole = Spot + Drill + Helical Bore"*) and apply them in one click to new parts.
   - **2.3 STL / Mesh 2.5D Feature Extraction:** Auto-detect flat Z-planes, cylindrical holes, and outer silhouettes from triangle meshes so STL models can use fast 2.5D strategies in addition to 3D surface passes.
3. **Multi-Part Assemblies, 2D Sheet Nesting, & PCB Isolation Milling:**
   - **3.1 2D Sheet Nesting & Multi-Part Arrays:** Pack multiple parts onto plate, plywood, or composite sheets with tool-diameter spacing, grain-direction rules, and automatic tabs.
   - **3.2 PCB Isolation Milling & Drilling (Gerber / Excellon):** Isolation routing, copper rub-out, Excellon drill import, and height-probe leveling hooks.
4. **Frictionless CAD Prep, Verification, & Ecosystem:**
   - **4.1 Live CAD Auto-Reload & Diff Preview:** Watch exported `.step`/`.dxf`/`.svg` files from FreeCAD/Fusion/Onshape, reload automatically on save, and visually highlight changed faces and re-matched selections.
   - **4.2 Broader Tool Library Interop & Printable Setup Sheets:** Import tool libraries from FreeCAD (`.fctb`), Carbide Create, and Vectric alongside Fusion 360, and generate printable HTML/PDF setup sheets with isometric views, WCS origin diagrams, stock dimensions, tool stickout checklists, and cycle times.
   - **4.3 Simulation Video Export:** Export smooth, deterministic MP4/WebM/GIF videos (and image sequences) directly from ChipCutter's 3D simulation timeline—supporting configurable resolution, frame rate, playback speed / time-lapse compression, camera orbit or locked viewport angle, optional HUD/timecode overlays, and headless CLI rendering (`chipcutter simulate --export-video`).
5. **Expanded Interactive GUI User-Journey, BDD Scenario Quality, & Visual Regression Testing:**
   - **5.1 Deepened GUI User-Journey, Visual Regression, & CI Governance:** Deepen interactive multi-step GUI user-journey coverage beyond Phase 28's headless `GuiDriver` parity (modal dialogs, interactive 3D gizmo drags, keyboard shortcuts, and visual/layout regression harnesses), expand behavioral coverage alongside new future phases under Rule 3, and add automated Rule 5 version-boundary governance checks in CI.
6. **Tutorials for Upcoming Future-Phase Capabilities:**
   - **6.1 Illustrated Guides & Sample Projects:** Dedicated illustrated guides and sample projects accompanying upcoming future-phase capabilities (guided operation setup, 2D nesting, and PCB isolation milling).
7. **Advanced Multi-Axis Toolpath & Surface-Finish Optimization:**
   - **7.1 Consistent Speed Control for 4-Axis Simultaneous Milling:** Maintain consistent effective tool-tip surface velocity and chipload across varying workpiece radii, steep radial transitions, and combined linear+rotary moves (inverse-time `G93` / kinematics-aware angular-rate clamping, corner/acceleration smoothing, and constant-engagement feed modulation) to eliminate speed spikes, dwell marks, and faceting on 4-axis simultaneous surfaces.
   - **7.2 4-Axis Milling Reachability Audit & Additional Rotary Strategies:** Audit 4-axis toolpath generation where reachable material is currently left uncut (e.g., deep axial pockets, steep side walls, off-axis cheek/web transitions, and undercut/shadowed zones accessible from alternate index angles or side-tilted passes), and add complementary rotary clearing/finishing strategies (such as rotary rest clearing, multi-angle indexed+simultaneous hybrid passes, and rotary waterline/pencil finishing) so reachable geometry is cleaned cleanly without manual workarounds. Specifically includes:
     1. **Eccentric / Off-Axis Orbital Helical Finishing (`X+Y+Z+A`):** Track an off-axis feature's moving center `(Y_c(A), Z_c(A))` so the endmill tip stays continuously tangent across all `360°` (`Y = -e sin φ, Z = e cos φ + r_pin`) without air loops.
     2. **Sub-Axis Hit vs. Empty-Air Distinction in `rotary_2linear`:** Allow `drop_cutter_rotary_at` to track genuine sub-axis contacts (`Some(z_hit < 0)`) through centerline voids (guarded by flute/stickout/web clearance) while keeping empty-air dead-zone misses (`None`) parked safely at/above safe retract instead of diving into the bed or clamping at `Z = 0`.
     3. **Track Flank Contact Height (`z_part`) in `rotary4axis_sim::probe_eccentric_void_tangent_c`:** Capture and smooth the already-computed flank contact height `z_part` (with lower-hemisphere taper when `z_part < r_floor`) instead of pinning void cells at constant `z_rel = -0.794 mm`, eliminating the ~6 mm vertical climb/plunge cliffs and figure-8 pretzel loops around the rotary axis on off-axis crankpins while preserving full underside accuracy (`-17%` air travel, `7.2×` smaller Z transition).
8. **Modular Plug-in System & Extension Interfaces:**
   - **8.1 Plugin Interfaces, Registry, & Module Lifecycle:** Design and implement a plug-in system so new functionality can be added as discrete modules—defining stable, versioned plugin interfaces/extension points (e.g., for toolpath strategies, post-processors, CAD/tool-library importers, and UI extensions) along with module discovery, registration, and lifecycle management.
   - **8.2 Migrate Existing Functionality into First-Party Modules:** Refactor selected existing built-in capabilities into modules built against the new plugin interfaces to validate the abstractions, decouple core subsystems, and establish reference examples for future extensions.
9. **Expanded Fixture & Workholding Library:**
   - **9.1 Makera Vise Models:** Add the Makera vise models to the available set of fixtures so users can select and simulate them directly in workholding setups.
10. **Internationalization & Localization:**
   - **10.1 Full UI & Text Translations:** Add translations for all user-facing text across ChipCutter's GUI, CLI, and documentation/messages so the application can be localized into multiple languages.
11. **Multi-Project Tabbed Workspace:**
   - **11.1 Tabbed Open Projects & Tab Management:** Support having multiple open projects simultaneously as tabs in the GUI, with the ability to close tabs individually as well as close all open tabs at once.
12. **Improved 2D Sketching Support:**
   - **12.1 Geometric Sketch Constraints:** Enhance 2D sketching with simple geometric constraints such as coincident, concentricity, parallelism, perpendicularity, and related sketch relations.
13. **Improved Model Placement & Multi-Model Positioning:**
   - **13.1 Viewport Transform Gizmo & Multi-Model Placement:** Improve model placement workflows—especially when working with multiple models—including an interactive movement/rotation gadget (transform gizmo) directly on the 3D viewport.
14. **V-Carve Toolpath & Post-Processing Investigation:**
   - **14.1 Unexpected Circles on Real Machine:** Investigate V-Carve machining issues causing unexpected circles to be cut on a physical machine (e.g., arc/G2/G3 generation, radius/center encoding, or toolpath corner artifacts).
15. **Sample Project Cleanup & Warning Fixes:**
   - **15.1 Resolve GUI Sample Warnings:** Fix warnings shown by the GUI for existing sample projects (for example, the preset material mismatch in the V-Carve sample).
16. **Operation UI Clarity & Visual Hierarchy:**
   - **16.1 Friendly Operation Inspector Layout:** Make the UI more approachable and "friendly" for operations by clearly and graphically representing the most important parameters and status up front, while tucking less important or advanced details "below the fold".
17. **Open-Boundary & Single-Face Pocket Operations:**
   - **17.1 Open-Pocket from Single Vertical Face:** Support a pocket operation where the user selects a single vertical face (which may be non-planar, such as cylindrical, rather than strictly planar) and the remaining bounds of the pocket are open against the stock (for example, rounding off the end of a bar). Unlike current tools that require a planar face or a full closed XY loop, the operation should infer the open outer boundary from the stock—or optionally allow selecting stock edges as part of a closed loop if the added UX complexity is warranted.
18. **2D Drawing Import & Group Scaling:**
   - **18.1 Scale Imported 2D Drawings as a Single Object:** When importing a 2D drawing containing multiple disjoint shapes, allow scaling (and transforming) the entire drawing together as a single object/group rather than only scaling individual shapes independently.
