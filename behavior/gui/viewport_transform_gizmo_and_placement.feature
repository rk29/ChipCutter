@gui @viewport
Feature: 3D Viewport Transform Handle, Pivot Switching, and Multi-Part Grid Placement
  As a CNC Machinist
  I want to toggle the 3D transform handle with keyboard shortcuts or inspector controls, drag axial and planar handles with snapping and single-step undo, switch transform pivots while arranging parts in a grid, and see clear live movement readouts
  So that interactive 3D part positioning in the viewport is fast, accurate, and visually legible

  @ignore
  Scenario: Activate the 3D transform gadget on a single-part setup using the keyboard shortcut or inspector toggle and dismiss it with Escape
    Given an open desktop workspace
    And the workspace contains an imported 3D model and a setup
    When I activate the 3D transform handle using the keyboard shortcut or Setup Inspector toggle
    And I press Escape to dismiss the 3D transform handle
    Then the 3D transform handle activates cleanly and dismisses on Escape

  @ignore
  Scenario: Drag axial and planar handles on the 3D transform gadget with snapping enabled and revert the entire drag with a single undo step
    Given an open desktop workspace
    And the workspace contains a placed part with the 3D transform handle active
    When I drag axial and planar handles on the 3D transform handle with snapping enabled
    And I invoke undo
    Then dragging the axial and planar handles moves the part by snapped increments and reverts completely in a single undo step

  @ignore
  Scenario: Switch the 3D transform gadget pivot between part center, bottom center, and work-coordinate origin while arranging multiple parts in a two-dimensional grid from the Setup Inspector
    Given an open desktop workspace
    And the workspace contains multiple imported 3D part models in the setup
    When I switch the 3D transform handle pivot between part-center, bottom-center, and wcs-origin
    And I arrange the setup parts in a two-dimensional grid from the Setup Inspector
    Then switching the transform pivot updates the handle anchor and the Setup Inspector arranges the parts into a two-dimensional grid

  @ignore
  Scenario: Render all axial, planar, and rotation handles alongside the live movement readout in the 3D viewport without visual corruption
    Given an open desktop workspace
    And the workspace contains a placed part with the 3D transform handle active
    When I capture a shaded 3D viewport snapshot with the 3D transform handle and live movement readout visible
    Then the captured 3D viewport snapshot renders all axial, planar, and rotation handles alongside the live movement readout without visual corruption
