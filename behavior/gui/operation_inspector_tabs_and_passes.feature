@gui @inspector
Feature: Operation Inspector Tool Data, Cutting Areas, Strategy Passes, Z-Heights, and Linking
  As a CNC Machinist
  I want to select cutters and material presets, edit coupled speeds and feeds, define cutting areas and keep-out regions, tune 2.5D, 3D, and 4th-axis rotary passes, and configure Z-height planes and linking entries directly in the Operation Inspector
  So that every machining operation reflects my exact tooling, boundary, pass, and lead-in choices with stable inspector layout

  Scenario: Unassigned operation displays the empty-tool guidance banner in the Operation Inspector Tool tab
    Given an open desktop workspace
    And the workspace contains an operation with compatible and incompatible cutters available in the tool library
    When I perform Tool tab action inspect-empty in the Operation Inspector
    Then the Operation Inspector confirms Tool tab action inspect-empty

  Scenario: Selecting an incompatible cutter displays an incompatibility warning in the Operation Inspector Tool tab
    Given an open desktop workspace
    And the workspace contains an operation with compatible and incompatible cutters available in the tool library
    When I perform Tool tab action select-incompatible in the Operation Inspector
    Then the Operation Inspector confirms Tool tab action select-incompatible

  Scenario: Assigning a compatible cutter binds it to the active operation in the Operation Inspector Tool tab
    Given an open desktop workspace
    And the workspace contains an operation with compatible and incompatible cutters available in the tool library
    When I perform Tool tab action assign-compatible in the Operation Inspector
    Then the Operation Inspector confirms Tool tab action assign-compatible

  Scenario: Selecting a mismatched material preset displays the Mismatch badge in the Operation Inspector Tool tab
    Given an open desktop workspace
    And the workspace contains an operation with compatible and incompatible cutters available in the tool library
    And a compatible cutter has been assigned in the Operation Inspector Tool tab
    When I perform Tool tab action select-mismatched-preset in the Operation Inspector
    Then the Operation Inspector confirms Tool tab action select-mismatched-preset

  Scenario: Switching to Use Derived activates Auto derived speeds in the Operation Inspector Tool tab
    Given an open desktop workspace
    And the workspace contains an operation with compatible and incompatible cutters available in the tool library
    And a compatible cutter has been assigned in the Operation Inspector Tool tab
    And a mismatched material preset is selected in the Operation Inspector Tool tab
    When I perform Tool tab action use-derived-preset in the Operation Inspector
    Then the Operation Inspector confirms Tool tab action use-derived-preset

  Scenario: Saving a derived material preset materializes a new preset on the active cutter
    Given an open desktop workspace
    And the workspace contains an operation with compatible and incompatible cutters available in the tool library
    And a compatible cutter has been assigned in the Operation Inspector Tool tab
    And the Operation Inspector Tool tab is using Auto derived speeds
    When I perform Tool tab action save-derived-preset in the Operation Inspector
    Then the Operation Inspector confirms Tool tab action save-derived-preset

  Scenario: Editing coupled speeds, feeds, chipload, and coolant overrides updates operation overrides with an RCT banner
    Given an open desktop workspace
    And the workspace contains an operation with compatible and incompatible cutters available in the tool library
    And a compatible cutter has been assigned in the Operation Inspector Tool tab
    When I perform Tool tab action edit-coupled-feeds in the Operation Inspector
    Then the Operation Inspector confirms Tool tab action edit-coupled-feeds

  Scenario: Resetting operation overrides restores every speed, feed, and coolant override to inherited defaults
    Given an open desktop workspace
    And the workspace contains an operation with compatible and incompatible cutters available in the tool library
    And a compatible cutter has been assigned in the Operation Inspector Tool tab
    And coupled cutting speeds, feeds, and coolant overrides have been edited in the Tool tab
    When I perform Tool tab action reset-overrides in the Operation Inspector
    Then the Operation Inspector confirms Tool tab action reset-overrides

  Scenario: Cycling 3D machining boundary sources and tool containment modes updates the Operation Inspector Geometry tab
    Given an open desktop workspace
    And the workspace contains 2D, 3D, and 4th-axis rotary operations with a 3D model, 2D sketches, and shared keep-out regions
    When I perform Geometry tab action cycle-3d-boundaries in the Operation Inspector
    Then the Operation Inspector confirms Geometry tab action cycle-3d-boundaries

  Scenario: Configuring 4th-axis rotary axial sources and angular presets updates the rotary cutting area readout
    Given an open desktop workspace
    And the workspace contains 2D, 3D, and 4th-axis rotary operations with a 3D model, 2D sketches, and shared keep-out regions
    When I perform Geometry tab action cycle-rotary-window in the Operation Inspector
    Then the Operation Inspector confirms Geometry tab action cycle-rotary-window

  Scenario: Configuring 2D pocket and contour cutting areas, pick modes, and sketch quick-select updates operation selections
    Given an open desktop workspace
    And the workspace contains 2D, 3D, and 4th-axis rotary operations with a 3D model, 2D sketches, and shared keep-out regions
    When I perform Geometry tab action configure-2d-quick-add in the Operation Inspector
    Then the Operation Inspector confirms Geometry tab action configure-2d-quick-add

  Scenario: Clearing selections in the Operation Inspector Geometry tab empties the active operation selection list
    Given an open desktop workspace
    And the workspace contains 2D, 3D, and 4th-axis rotary operations with a 3D model, 2D sketches, and shared keep-out regions
    And sketch selections have been quick-added to the 2D pocket operation in the Geometry tab
    When I perform Geometry tab action clear-selections in the Operation Inspector
    Then the Operation Inspector confirms Geometry tab action clear-selections

  Scenario: Creating a shared keep-out region in the Geometry tab increments the shared region count
    Given an open desktop workspace
    And the workspace contains 2D, 3D, and 4th-axis rotary operations with a 3D model, 2D sketches, and shared keep-out regions
    When I perform Geometry tab action create-shared-keepout in the Operation Inspector
    Then the Operation Inspector confirms Geometry tab action create-shared-keepout

  Scenario: Enabling Avoid All Setup Fixtures in the Geometry tab activates fixture avoidance on the operation
    Given an open desktop workspace
    And the workspace contains 2D, 3D, and 4th-axis rotary operations with a 3D model, 2D sketches, and shared keep-out regions
    When I perform Geometry tab action enable-avoid-all-fixtures in the Operation Inspector
    Then the Operation Inspector confirms Geometry tab action enable-avoid-all-fixtures

  Scenario: Detaching a linked shared keep-out region in the Geometry tab converts it to a local keep-out
    Given an open desktop workspace
    And the workspace contains 2D, 3D, and 4th-axis rotary operations with a 3D model, 2D sketches, and shared keep-out regions
    And a shared keep-out region has been created and linked in the Geometry tab
    When I perform Geometry tab action detach-shared-keepout in the Operation Inspector
    Then the Operation Inspector confirms Geometry tab action detach-shared-keepout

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
    When I edit 3D surfacing, undercut/deburr, and 4th-axis rotary pass options in the Passes tab
    Then all 5 3D surfacing pass modes update in the Operation Inspector
    And 3D deburring and undercut cards update in the Operation Inspector
    And 4th-axis rotary pass modes update in the Operation Inspector

  Scenario: Toggling Z-planes and switching height references renders rotary and V-carve contextual banners in the Heights tab
    Given an open desktop workspace
    And the workspace contains 3D surfacing, 3D deburring, 3D undercut, and 4th-axis rotary operations
    When I toggle Show Z-Planes with Bottom Ref edits across rotary and V-carve operations in the Heights tab
    Then Show Z-Planes and Bottom Ref toggle in the Heights tab
    And rotary Outer Radius and V-carve Flat Depth notices render in the Heights tab

  Scenario: Cycling retract policy, entry modes, and independent lead-out controls updates the Operation Inspector Linking tab
    Given an open desktop workspace
    And the workspace contains 3D surfacing, 3D deburring, 3D undercut, and 4th-axis rotary operations
    When I cycle retract policy, all 4 entry modes, and disable Mirror Lead-In in the Operation Inspector Linking tab
    Then all 4 entry modes apply including Pre-Drill X and disabling Mirror Lead-In reveals Tangent Lead-Out
