@gui @inspector
Feature: Operation Inspector Tool Data, Cutting Areas, Strategy Passes, Z-Heights, and Linking
  As a CNC Machinist
  I want to select cutters and material presets, edit coupled speeds and feeds, define cutting areas and keep-out regions, tune 2.5D, 3D, and 4th-axis rotary passes, and configure Z-height planes and linking entries directly in the Operation Inspector
  So that every machining operation reflects my exact tooling, boundary, pass, and lead-in choices with stable inspector layout

  Scenario: Assigning an incompatible cutter warns and switching to a compatible cutter binds it in the Operation Inspector Tool tab
    Given an open desktop workspace
    And the workspace contains an operation with compatible and incompatible cutters available in the tool library
    When I select an incompatible cutter and then assign a compatible cutter in the Operation Inspector Tool tab
    Then the Operation Inspector Tool tab displays the empty and incompatibility banners and binds the compatible cutter

  Scenario: Switching to a mismatched material preset and saving a derived preset materializes it on the tool
    Given an open desktop workspace
    And the workspace contains an operation with compatible and incompatible cutters available in the tool library
    When I select a mismatched material preset, switch to Use Derived, and save the preset in the Tool tab
    Then the Operation Inspector Tool tab displays the Mismatch badge, activates Auto derived speeds, and saves a new tool preset

  Scenario: Editing coupled speeds, feeds, chipload, and coolant overrides resets all overrides to inherited defaults
    Given an open desktop workspace
    And the workspace contains an operation with compatible and incompatible cutters available in the tool library
    When I edit coupled cutting speeds, feeds, and coolant overrides and click Reset in the Tool tab
    Then coupled speeds and feeds update with an RCT banner and clicking Reset restores every override to inherited

  Scenario: Cycling 3D machining boundary sources and tool containment modes updates the Operation Inspector Geometry tab
    Given an open desktop workspace
    And the workspace contains 2D, 3D, and 4th-axis rotary operations with a 3D model, 2D sketches, and shared keep-out regions
    When I cycle 3D machining boundary sources, silhouette hole fill, and tool containment modes in the Geometry tab
    Then all 4 boundary sources and 3 tool containment modes update and silhouette fill-through-holes toggles

  Scenario: Configuring 4th-axis rotary axial sources and angular presets updates the rotary cutting area readout
    Given an open desktop workspace
    And the workspace contains 2D, 3D, and 4th-axis rotary operations with a 3D model, 2D sketches, and shared keep-out regions
    When I cycle 4th-axis rotary axial sources, containment, and angular presets in the Operation Inspector Geometry tab
    Then the Geometry tab renders the live Effective U readout and applies all 4 axial sources and 3 angular presets

  Scenario: Configuring 2D pocket and contour cutting areas, pick modes, and sketch quick-select updates operation selections
    Given an open desktop workspace
    And the workspace contains 2D, 3D, and 4th-axis rotary operations with a 3D model, 2D sketches, and shared keep-out regions
    When I toggle 2D pocket and contour cutting areas, pick modes, and sketch quick-select in the Geometry tab
    Then pocket boundary mode, 6 pick modes, sketch quick-add and clear, and contour stock clipping all update

  Scenario: Creating, linking, and detaching shared keep-out regions works inside the Operation Inspector Geometry tab
    Given an open desktop workspace
    And the workspace contains 2D, 3D, and 4th-axis rotary operations with a 3D model, 2D sketches, and shared keep-out regions
    When I create a shared keep-out region, toggle Avoid All Setup Fixtures, and detach it to local in the Geometry tab
    Then the shared keep-out region count increments and fixture avoidance and local detachment both succeed

  Scenario Outline: Editing <strategy> pass parameters in the Operation Inspector Passes tab persists strategy controls
    Given an open desktop workspace
    And the workspace contains 2.5D milling, drilling, threading, chamfer, engraving, and undercut operations
    When I edit <strategy> pass parameters in the Operation Inspector Passes tab
    Then the Operation Inspector Passes tab updates the <strategy> strategy parameters with 0 exotic glyphs

    Examples:
      | strategy      |
      | facing        |
      | pocket-2d     |
      | contour-2d    |
      | drill-bore    |
      | thread-mill   |
      | chamfer-trace |
      | v-carve       |
      | slot-undercut |
      | dovetail      |

  Scenario: Editing 3D surfacing, deburring, undercut, and 4th-axis rotary pass options updates strategy state in the Operation Inspector
    Given an open desktop workspace
    And the workspace contains 3D surfacing, 3D deburring, 3D undercut, and 4th-axis rotary operations
    When I edit 3D surfacing, deburr and undercut, and 4th-axis rotary pass options in the Passes tab
    Then all 5 3D surfacing passes, deburr and undercut cards, and rotary pass modes update in the Operation Inspector

  Scenario: Toggling Z-planes and switching height references renders rotary and V-carve contextual banners in the Heights tab
    Given an open desktop workspace
    And the workspace contains 3D surfacing, 3D deburring, 3D undercut, and 4th-axis rotary operations
    When I toggle Show Z-Planes and switch Bottom Ref across rotary and V-carve operations in the Heights tab
    Then Show Z-Planes and Bottom Ref toggle and rotary Outer Radius and V-carve Flat Depth notices render

  Scenario: Cycling retract policy, entry modes, and independent lead-out controls updates the Operation Inspector Linking tab
    Given an open desktop workspace
    And the workspace contains 3D surfacing, 3D deburring, 3D undercut, and 4th-axis rotary operations
    When I cycle retract policy, all 4 entry modes, and disable Mirror Lead-In in the Operation Inspector Linking tab
    Then all 4 entry modes apply including Pre-Drill X and disabling Mirror Lead-In reveals Tangent Lead-Out
