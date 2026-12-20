@cam @lifecycle @feed-optimization @advisor
Feature: Operation Lifecycle, Feedrate Optimization, and Machinability Advisor
  As a CNC Machinist
  I want suppressed operations excluded from generation and posting, upstream edits to flag downstream rest operations out of date, feedrate optimization to slow only high-engagement cuts, and the Machinability Advisor to flag and fix critical hazards
  So that shop-floor programs stay safe, consistent, and free of tool-breaking cutting parameters

  Scenario: Suppressing an operation excludes it from toolpath generation and posted G-code
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a 2d-pocket operation with a larger-flat-endmill cutter
    And the operation uses sharp-corner-pocket
    And a 2d-pocket operation with a smaller-flat-endmill cutter
    And the operation uses rest-machining-from-previous
    And a facing operation
    And the operation uses lifecycle-pregenerated-extra
    And the additional operation is suppressed in the setup
    When I generate toolpaths for the setup
    And I post G-code for the setup
    Then the suppressed operation is excluded from the generated-toolpaths
    And the suppressed operation is excluded from the posted-gcode

  Scenario: Editing an upstream roughing operation flags both roughing and downstream rest operations out of date
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a 2d-pocket operation with a larger-flat-endmill cutter
    And the operation uses sharp-corner-pocket
    And a 2d-pocket operation with a smaller-flat-endmill cutter
    And the operation uses rest-machining-from-previous
    And a facing operation
    And the operation uses lifecycle-pregenerated-extra
    And baseline toolpaths have been generated for the setup
    When I edit the upstream roughing operation parameters
    Then both the edited roughing operation and the downstream rest machining operation are flagged out of date

  Scenario: Engagement-aware feedrate optimization slows cutting moves into concave arcs and sharp corners without altering rapids, plunges, or canned drill cycles
    Given a through-hole-plate 3D model
    And a 3-axis setup with exact-model-box stock
    And a 2d-pocket operation with a flat-endmill cutter
    And the operation uses corner-and-concave-arc-pocket
    And a drilling operation with a twist-drill cutter
    And the operation uses deep-peck-breakthrough
    And baseline toolpaths have been generated for the setup
    When I enable engagement-aware feedrate optimization for the setup
    And I generate toolpaths for the setup
    Then cutting moves entering sharp corners and concave arcs slow down below the nominal feedrate
    And rapid moves, plunge moves, and canned drill cycles remain completely unaltered

  Scenario: The Machinability Advisor flags critical cutting hazards against workpiece material and machine limits
    Given a pure-2d setup with rectangular-box stock
    And a 2d-contour operation with a flat-endmill cutter
    And the operation uses aggressive-low-power-cut
    When I run the Machinability Advisor on the setup
    Then the Machinability Advisor reports critical-cutting-hazard

  Scenario: Applying the Machinability Advisor's recommended fix resolves critical cutting hazards
    Given a pure-2d setup with rectangular-box stock
    And a 2d-contour operation with a flat-endmill cutter
    And the operation uses aggressive-low-power-cut
    And the Machinability Advisor has evaluated the setup
    When I apply the recommended Machinability Advisor fixes
    And I run the Machinability Advisor on the setup
    Then the Machinability Advisor reports zero-critical-hazards
