@gui @viewport
Feature: 3D Viewport Transform Handle, Pivot Switching, and Multi-Part Grid Placement
  As a CNC Machinist
  I want to toggle the 3D transform handle with keyboard shortcuts or inspector controls, drag axial and planar handles with snapping and single-step undo, switch transform pivots while arranging parts in a grid, and see clear live movement readouts
  So that interactive 3D part positioning in the viewport is fast, accurate, and visually legible

  Scenario: Activate the 3D transform gadget in Translate mode on a single-part setup
    Given an open desktop workspace
    And the workspace contains an imported 3D model and a setup
    When I activate the 3D transform handle in Translate mode
    Then the 3D transform handle is active in Translate mode

  Scenario: Switch an active 3D transform gadget to Rotate mode
    Given an open desktop workspace
    And the workspace contains a placed part with the 3D transform handle active
    When I switch the 3D transform handle to Rotate mode
    Then the 3D transform handle is active in Rotate mode

  Scenario: Dismiss an active 3D transform gadget with Escape
    Given an open desktop workspace
    And the workspace contains a placed part with the 3D transform handle active
    When I press Escape to dismiss the 3D transform handle
    Then the 3D transform handle is inactive

  Scenario Outline: Dragging the <handle> handle on the 3D transform gadget with snapping moves the part by snapped increments
    Given an open desktop workspace
    And the workspace contains a placed part with the 3D transform handle active
    When I drag the <handle> handle on the 3D transform handle with snapping enabled
    Then dragging the <handle> handle moves the part by integer multiples of the snap step

    Examples:
      | handle    |
      | axial-x   |
      | planar-xz |
      | planar-yz |

  Scenario: Undoing a snapped 3D transform gadget drag restores the pre-drag part coordinates in a single undo step
    Given an open desktop workspace
    And the workspace contains a placed part with the 3D transform handle active
    And the planar-yz handle on the 3D transform handle has been dragged with snapping enabled
    When I invoke undo
    Then undo restores the pre-drag part coordinates in a single undo step

  Scenario: Switching the 3D transform gadget pivot updates the handle anchor across part-center, bottom-center, and wcs-origin
    Given an open desktop workspace
    And the workspace contains multiple imported 3D part models in the setup
    When I switch the 3D transform handle pivot between part-center, bottom-center, and wcs-origin
    Then switching the transform pivot updates the handle anchor to distinct part-center, bottom-center, and origin coordinates

  Scenario: Arranging multiple parts in a two-dimensional grid from the Setup Inspector places non-overlapping rows
    Given an open desktop workspace
    And the workspace contains multiple imported 3D part models in the setup
    When I arrange the setup parts in a two-dimensional grid from the Setup Inspector
    Then the Setup Inspector arranges the parts into a multi-row two-dimensional grid

  Scenario: Render all axial, planar, and rotation handles alongside the live movement readout in the 3D viewport without visual corruption
    Given an open desktop workspace
    And the workspace contains a placed part with the 3D transform handle active
    When I capture a shaded 3D viewport snapshot with the 3D transform handle and live movement readout visible
    Then the captured 3D viewport snapshot renders all axial, planar, and rotation handles alongside the live movement readout without visual corruption
