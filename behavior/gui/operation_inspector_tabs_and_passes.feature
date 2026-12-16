@gui @inspector
Feature: Operation Inspector Tool Data, Cutting Areas, Strategy Passes, Z-Heights, and Linking
  As a CNC Machinist
  I want to select cutters and material presets, edit coupled speeds and feeds, define cutting areas and keep-out regions, tune 2.5D, 3D, and 4th-axis rotary passes, and configure Z-height planes and linking entries directly in the Operation Inspector
  So that every machining operation reflects my exact tooling, boundary, pass, and lead-in choices with stable inspector layout

  Scenario: Selecting cutters, switching material presets, and editing coupled speeds and feeds in the Operation Inspector Tool tab updates cutting parameters cleanly
    Given an open desktop workspace
    And the workspace contains an operation with compatible and incompatible cutters available in the tool library
    When I select a cutter, switch material presets, toggle chipload locking, edit coupled spindle speed, surface speed, feedrate, chipload, and coolant, and reset overrides in the Operation Inspector Tool tab
    Then the Operation Inspector Tool tab couples speeds and feeds accurately, materializes derived presets, and resets overrides cleanly

  Scenario: Configuring cutting area boundaries, rotary axial windows, and keep-out regions in the Operation Inspector Geometry tab updates boundary settings cleanly
    Given an open desktop workspace
    And the workspace contains 2D, 3D, and 4th-axis rotary operations with a 3D model, 2D sketches, and shared keep-out regions
    When I configure machining boundaries, pocket and contour cutting areas, rotary axial and angular windows, interactive pick modes, and shared keep-out regions in the Operation Inspector Geometry tab
    Then the Operation Inspector Geometry tab applies boundary modes, tool containment, rotary windows, selection expansion, and keep-out links accurately

  Scenario: Configuring 2.5D milling, drilling, threading, chamfer, engraving, and undercut passes in the Operation Inspector Passes tab updates strategy parameters cleanly
    Given an open desktop workspace
    And the workspace contains 2.5D milling, drilling, threading, chamfer, engraving, and undercut operations
    When I edit pass parameters across facing, 2D pocket, 2D contour with holding tabs, drilling, thread milling, chamfer, engraving, slot undercut, and dovetail in the Operation Inspector Passes tab
    Then every 2.5D and specialty strategy updates its pass parameters and holding tab settings cleanly in the Operation Inspector

  Scenario: Configuring 3D surfacing, 3D deburring, 4th-axis rotary passes, Z-heights, and linking in the Operation Inspector updates operation settings cleanly
    Given an open desktop workspace
    And the workspace contains 3D surfacing, 3D deburring, 3D undercut, and 4th-axis rotary operations
    When I edit 3D surfacing, deburring, and rotary pass options, Z-height references, and linking entry and lead settings in the Operation Inspector
    Then 3D and rotary pass modes, Z-height planes, and linking entry and lead-out settings update accurately in the Operation Inspector
