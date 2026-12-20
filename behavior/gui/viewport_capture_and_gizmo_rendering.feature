@gui @viewport
Feature: 3D Viewport Snapshot Capture and Visual Guide Rendering
  As a CNC Machinist
  I want captured 3D viewport snapshots to render my part model, stock, fixtures, toolpaths, simulated material removal, machining overlays, and interactive guides accurately
  So that both visual reviews and automation inspections reflect the exact state of the 3D machining scene

  Scenario: Capturing a shaded 3D viewport snapshot displays the imported part, raw stock, work coordinate origin, and fixtures
    Given an open desktop workspace
    And the workspace contains an imported 3D model, raw stock, and enabled fixtures
    When I capture a shaded 3D viewport snapshot for part-stock-and-fixtures
    Then the captured 3D viewport snapshot contains a non-blank shaded render of the part, stock, origin triad, and fixtures

  Scenario: Capturing a 3D viewport snapshot displays generated toolpaths, the cutter assembly, and simulated stock
    Given an open desktop workspace
    And the workspace contains generated toolpaths and completed stock simulation results
    When I capture a shaded 3D viewport snapshot for toolpaths-cutter-and-simulated-stock
    Then the captured 3D viewport snapshot contains a non-blank shaded render with changed pixels over baseline for cutting passes, cutter assembly, and simulated stock

  Scenario: Capturing a 3D viewport snapshot displays machining boundaries, keep-out regions, reach warnings, and measurement callouts
    Given an open desktop workspace
    And the workspace contains machining boundaries, keep-out regions, reach analysis, and an active measurement
    When I capture a shaded 3D viewport snapshot for boundaries-keepouts-reach-and-measure
    Then the captured 3D viewport snapshot contains a non-blank shaded render with changed pixels over baseline for boundaries, keep-out volume, reach shading, and measurement overlay

  Scenario: Capturing a 3D viewport snapshot displays part transform, stock origin, rotary axis, and active 2D sketch visual guides
    Given an open desktop workspace
    And the workspace contains a placed part, a 4th-axis rotary setup, and an active 2D sketch
    When I capture a shaded 3D viewport snapshot for transform-wcs-rotary-and-sketch-guides
    Then the captured 3D viewport snapshot contains a non-blank shaded render with changed pixels over baseline for part transform handle, triad, rotary axis, and 2D sketch guides
