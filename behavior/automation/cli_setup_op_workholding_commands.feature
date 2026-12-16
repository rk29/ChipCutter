@automation
Feature: Command-Line Setup Stock, Work Coordinate Systems, Model Poses, Operations, and Workholding
  As a CNC Machinist
  I want to configure every setup stock shape, work coordinate origin and alignment, rotary kinematics, model pose, machining operation parameter, and workholding fixture or wizard from the command-line
  So that multi-setup 3-axis and 4-axis jobs can be scripted end-to-end without dropping into a desktop editor

  Scenario: Command-line setup stock modes, work coordinate origins, alignments, and stock carryover resolve and persist cleanly
    Given a through-hole-plate 3D model
    And a 3-axis setup with exact-model-box stock
    When I configure relative-box stock on the setup via the command-line
    And I configure fixed-box stock on the setup via the command-line
    And I configure relative-cylinder stock on the setup via the command-line
    And I configure fixed-cylinder stock on the setup via the command-line
    And I configure setup work coordinate slots, box anchors, feature and datum-pin origins, orientation alignments, and stock carryover via the command-line
    Then every command-line stock mode, work coordinate origin, orientation alignment, and carryover configuration persists accurately and rejects invalid inputs

  Scenario: Command-line setup rotary kinematics, rigid model poses, per-part placements, and standalone model transforms persist accurately
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I configure 4th-axis rotary kinematics and target bodies on the setup via the command-line
    And I apply command-line model transforms at project-model scope
    And I apply command-line model transforms at setup-pose scope
    And I apply command-line model transforms at part-placement scope
    Then setup rotary kinematics, rigid setup poses, per-part placements, and project-wide model scaling and alignment persist cleanly while rejecting non-rigid setup scaling

  Scenario: Command-line operation authoring configures all machining strategies, heights, passes, tabs, rest machining, feed optimization, rotary modes, and selections
    Given a through-hole-plate 3D model
    And a 3-axis setup with exact-model-box stock
    When I add and edit command-line operations across 2.5D, 3D, specialty, and rotary strategies with heights, passes, boundaries, holding tabs, rest machining, feed optimization, and rotary modes
    And I bind CAD faces, edges, cylindrical holes, and 2D sketch selections and exercise operation list, inspect, suppress, duplicate, reorder, and remove commands
    Then every command-line operation strategy, parameter override, geometry selection, and lifecycle update persists cleanly while rejecting invalid operation inputs

  Scenario: Command-line parametric workholding fixtures, modular fixture plates, and flip and soft-jaw wizards resolve with valid geometry
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    When I add parametric vises, toe clamps, spoilboards, V-blocks, parallels, setup blocks, and rotary workholding fixtures via the command-line
    And I build a modular fixture plate with snapped dowel pins and bolt-down clamps and run the flip-jig, plate-flip, and soft-jaw wizards via the command-line
    Then every command-line workholding fixture, fixture plate assembly, and generated wizard setup resolves with valid bounds and persists cleanly
